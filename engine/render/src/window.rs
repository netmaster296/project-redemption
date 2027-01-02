//! The interactive viewer: a window with a free camera over the scene, or (--play) the player
//! walking the area's walkmesh with the camera following.
//!
//! Controls: hold the right mouse button and move to look; W/S forward and back, A/D
//! sideways, Q/E down and up, Shift to move faster; P prints the camera as a --camera
//! argument; F12 saves a screenshot (redemption-N.png); Space pauses animation; Escape quits.
//! With --play, W/S drive the player forward and back and Z/C sideways relative to the camera
//! (running, as the game's player does; Shift walks), A/D turn the camera (the game's rotate
//! keys), the right mouse button held is the game's mouse look, Tab switches to the free
//! camera and back, and F4 saves the game (`save_game`, set by redemption main for --save-to).
//! The camera is the game's follow camera (follow.rs); creatures move and animate as motion.rs
//! says.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

use glam::{Vec2, Vec3};

use crate::camera::Camera;
use crate::follow::{FollowCamera, FollowInput};
use crate::gpu::{Gpu, Options};
use crate::motion::{Mover, PlayMotion};
use crate::overlay::{Framed, Overlay, Request, SaveRequest, Takeover};
use crate::player::{Ground, Moved, PlayerController, Route, World};
use crate::scene::Scene;

/// Mouse look: degrees of turn per pixel of mouse travel (the game turns by its Mouse
/// Sensitivity × CExoInput's travel, whose unit isn't pixels; this is the viewer's scale).
const MOUSE_LOOK_DEGREES: f32 = 0.15;

/// --play: the player on the walkmesh, its creature in the scene, and the follow camera.
pub struct Play {
    pub player: PlayerController,
    pub world: World,
    /// The player as the walk tests see it.
    pub walker: tsl_walkmesh::Walker,
    /// The player's creature, if its model loaded.
    pub instance: Option<usize>,
    /// The game's follow camera (follow.rs) and this frame's input to it (the window or
    /// --drive sets it before each frame; the one-shot parts are cleared after).
    pub follow: FollowCamera,
    pub follow_input: FollowInput,
    /// Whether the keys walk the player (else they fly the free camera).
    pub driving: bool,
    /// Doors whose animations are opening or closing them, and when (scene time) the door's
    /// new state takes effect (its walkmesh with it): the animation's "door" event, else its
    /// end (MoveNextDoorState).
    pub doors: Vec<(tsl_world::ObjectId, f32)>,
    /// The player's subareas and the area's transition state (player.rs), for --play without a
    /// server: with one (--scripts' overlay) the server's handlers decide (`server_travel`).
    pub travel: crate::player::Travel,
    /// Set by an overlay whose simulation runs the server (--scripts): the player's moves reach
    /// the server's subareas and transition handlers there, and `travel` isn't run.
    pub server_travel: bool,
    /// G: a walk to the next waypoint the server's pathfinder planned (the area's path points
    /// and pathfinding scratch, the last waypoint chosen); keys cancel it.
    pub route: Option<Route>,
    /// The creature G's route met at its last step, waiting for the server walk's way round it (`Route::walk_round`, which
    /// the overlay holding the simulation runs before the next frame); a frame that finds it still here ends the walk.
    /// Its id is in the WALKING world's numbering (`world`: --play's own copy of the area under `World::Sim`, whose creatures
    /// are numbered of their own; the server's under `World::Server`, where it is the simulation's): the overlay maps it with
    /// `walk_creatures::sim_creature_met` before the simulation is asked about it, and nothing else may.
    pub route_detour: Option<u32>,
    pub paths: tsl_sim::path::Paths,
    pub waypoint: usize,
    /// The keys' drive and the moving creatures (motion.rs).
    pub motion: PlayMotion,
    /// The free look, death and navigate cameras (camera_view.rs): one up runs instead of the
    /// follow camera.
    pub modes: crate::camera_view::ModeCameras,
    /// The party's formation offsets as the simulation holds them (CSWParty and, which InvertFormation mirrors
    /// when the followers double back on a walk and a module change keeps): put there by the simulation's frame so the next
    /// module's arrival (main.rs `travel_to`) places the scene's party members by it, as PositionParty does. None before the
    /// simulation has said.
    pub party_formation: Option<[[f32; 3]; 2]>,
    /// Opt-in Redeemed combat playtest override (`false` in 100% vanilla mode): when `true`,
    /// `Play::frame` leaves `self.instance`'s evaluated `PoseGraph` pose untouched while still
    /// updating attached heads/weapons/sabers and the rest of the scene.
    pub pose_override: bool,
    /// Opt-in render-only hitstop micro-shake offset (`Vec3::ZERO` in 100% vanilla mode).
    pub shake_offset: Vec3,
    /// Opt-in locomotion speed multiplier (`1.0` in 100% vanilla mode; e.g. `1.50` under Master Force Speed).
    pub speed_multiplier: f32,
    /// True while the controlled creature is debilitated (stunned, horrified, paralyzed, frozen):
    /// blocks WASD / route movement so the player cannot walk out of crowd control.
    pub debilitated: bool,
    /// True while the controlled creature has active stealth mode (`perception.stealth_mode != 0`).
    pub stealth: bool,
    /// True while the controlled creature has the Stealth Run feat (`feat.2da` row 197 / `0xc5`).
    pub stealth_run: bool,
    /// Active overlay/cutscene/security-camera override so `Scene::set_view` and `step_sight`
    /// evaluate visibility from the actual displayed camera rather than the follow camera (R2-20).
    pub view_override: Option<Camera>,
}

/// Visual 3D projectile silhouette for ranged blaster/crossbow/sonic bolts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BoltProjectileShape {
    /// Classic Star Wars volumetric laser/plasma bolt (`RedBlaster`, `YellowMiningLaser`, `BlueIon`, `WhiteDisruptor`).
    #[default]
    LaserBolt,
    /// Expanding concentric shimmering sonic wave rings (`Sonic_Pistol` / `Sonic_Rifle`, `ammunitiontypes.2da` row 4).
    SonicWave,
    /// Plasma-sheathed Bowcaster / War Crossbow energy quarrel (`Bowcaster`, `ammunitiontypes.2da` row 5).
    QuarrelBolt,
}

/// Authentic KOTOR II ranged projectile color, shape & audio archetype derived from
/// `baseitems.2da::AmmunitionType` + `ammunitiontypes.2da` (plus Peragus Mining Laser detection).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WeaponBoltStyle {
    /// Standard/Heavy/Hold-Out Blaster Pistol, Carbine, Rifle, Repeating Blaster (`ammunitiontypes.2da` row 1).
    #[default]
    RedBlaster,
    /// Bowcaster / War Crossbow (`base_item == 19`, `ammunitiontypes.2da` row 5) — emerald plasma quarrel!
    GreenBowcaster,
    /// Peragus Mining Laser (`mining` tag/resref & Peragus Mining Droids) — bright yellow industrial beam!
    YellowMiningLaser,
    /// Ion Pistol (`15`) / Ion Rifle (`18`) (`ammunitiontypes.2da` row 2) — electric blue/cyan ion bolt!
    BlueIon,
    /// Disruptor Pistol (`16`) / Disruptor Rifle (`21`) / Heavy Repeater (`24`) (`ammunitiontypes.2da` row 3) — silver-white bolt!
    WhiteDisruptor,
    /// Sonic Pistol (`17`) / Sonic Rifle (`22`) (`ammunitiontypes.2da` row 4) — expanding sonic wave rings!
    SonicWave,
}

impl WeaponBoltStyle {
    /// 3D projectile shape used by the HUD/world VFX renderer.
    #[inline]
    pub const fn shape(self) -> BoltProjectileShape {
        match self {
            Self::SonicWave => BoltProjectileShape::SonicWave,
            Self::GreenBowcaster => BoltProjectileShape::QuarrelBolt,
            Self::RedBlaster
            | Self::YellowMiningLaser
            | Self::BlueIon
            | Self::WhiteDisruptor => BoltProjectileShape::LaserBolt,
        }
    }

    /// Primary plasma sheath RGBA `[r, g, b, a]` for standard vs heavy (`PowerBlast`/`SniperShot`) bolts.
    #[inline]
    pub const fn bolt_color(self, heavy: bool) -> [f32; 4] {
        match (self, heavy) {
            (Self::RedBlaster, false) => [1.0, 0.16, 0.10, 0.98],
            (Self::RedBlaster, true) => [1.0, 0.34, 0.10, 1.0],
            (Self::GreenBowcaster, false) => [0.22, 0.96, 0.30, 0.98],
            (Self::GreenBowcaster, true) => [0.44, 1.0, 0.46, 1.0],
            (Self::YellowMiningLaser, false) => [1.0, 0.88, 0.14, 0.98],
            (Self::YellowMiningLaser, true) => [1.0, 0.96, 0.38, 1.0],
            (Self::BlueIon, false) => [0.22, 0.72, 1.0, 0.98],
            (Self::BlueIon, true) => [0.46, 0.90, 1.0, 1.0],
            (Self::WhiteDisruptor, false) => [0.90, 0.95, 1.0, 0.98],
            (Self::WhiteDisruptor, true) => [1.0, 1.0, 1.0, 1.0],
            (Self::SonicWave, false) => [0.44, 0.86, 1.0, 0.96],
            (Self::SonicWave, true) => [0.68, 0.96, 1.0, 1.0],
        }
    }

    /// Matching `(core, outer)` barrel muzzle flash spark RGBA colors.
    #[inline]
    pub const fn muzzle_colors(self, heavy: bool) -> ([f32; 4], [f32; 4]) {
        match self {
            Self::RedBlaster => (
                if heavy { [1.0, 0.90, 0.56, 1.0] } else { [1.0, 0.76, 0.46, 1.0] },
                [1.0, 0.22, 0.12, 0.96],
            ),
            Self::GreenBowcaster => (
                [0.80, 1.0, 0.82, 1.0],
                [0.22, 0.94, 0.30, 0.96],
            ),
            Self::YellowMiningLaser => (
                [1.0, 0.98, 0.72, 1.0],
                [1.0, 0.84, 0.12, 0.96],
            ),
            Self::BlueIon => (
                [0.84, 0.97, 1.0, 1.0],
                [0.24, 0.76, 1.0, 0.96],
            ),
            Self::WhiteDisruptor => (
                [1.0, 1.0, 1.0, 1.0],
                [0.84, 0.90, 1.0, 0.96],
            ),
            Self::SonicWave => (
                [0.84, 0.98, 1.0, 1.0],
                [0.44, 0.86, 1.0, 0.92],
            ),
        }
    }

    /// Matching 3-tone `(hot_core, mid_spark, outer_ember)` wall/body impact spark RGBA colors.
    #[inline]
    pub const fn impact_spark_colors(self) -> ([f32; 4], [f32; 4], [f32; 4]) {
        match self {
            Self::RedBlaster => ([1.0, 0.94, 0.78, 1.0], [1.0, 0.42, 0.14, 0.96], [0.95, 0.16, 0.08, 0.94]),
            Self::GreenBowcaster => ([0.88, 1.0, 0.86, 1.0], [0.32, 0.98, 0.38, 0.96], [0.14, 0.72, 0.22, 0.94]),
            Self::YellowMiningLaser => ([1.0, 0.99, 0.80, 1.0], [1.0, 0.88, 0.18, 0.96], [0.96, 0.64, 0.08, 0.94]),
            Self::BlueIon => ([0.92, 0.99, 1.0, 1.0], [0.34, 0.86, 1.0, 0.96], [0.16, 0.56, 0.96, 0.94]),
            Self::WhiteDisruptor => ([1.0, 1.0, 1.0, 1.0], [0.88, 0.93, 1.0, 0.96], [0.68, 0.76, 0.92, 0.92]),
            Self::SonicWave => ([0.90, 0.99, 1.0, 1.0], [0.54, 0.88, 1.0, 0.92], [0.34, 0.66, 0.92, 0.86]),
        }
    }

    /// True if standard KOTOR II personal energy shields absorb this bolt's energy damage
    /// (Disruptors deal unstoppable damage & Sonic weapons bypass pure energy shields!).
    #[inline]
    pub const fn is_energy_shield_absorbed(self) -> bool {
        matches!(
            self,
            Self::RedBlaster | Self::GreenBowcaster | Self::YellowMiningLaser | Self::BlueIon
        )
    }

    /// Shield drain multiplier (`BlueIon` shreds personal energy shields 1.5x faster!).
    #[inline]
    pub const fn shield_drain_mult(self) -> f32 {
        match self {
            Self::BlueIon => 1.50,
            _ => 1.0,
        }
    }

    /// Verified retail KOTOR II `ammunitiontypes.2da` projectile model resref (`model0` / `model1`).
    #[inline]
    pub const fn default_bolt_model(self, heavy: bool) -> &'static str {
        match (self, heavy) {
            (Self::RedBlaster | Self::YellowMiningLaser, false) => "w_laserfire_r",
            (Self::RedBlaster | Self::YellowMiningLaser, true) => "w_lfire_pb_r1",
            (Self::BlueIon, false) => "w_laserfire_b",
            (Self::BlueIon, true) => "w_lfire_pb_b1",
            (Self::WhiteDisruptor, false) => "w_laserfire_w",
            (Self::WhiteDisruptor, true) => "w_lfire_pb_w1",
            (Self::SonicWave, false) => "w_laserfire_s",
            (Self::SonicWave, true) => "w_lfire_pb_s1",
            (Self::GreenBowcaster, false) => "w_laserfire_bc",
            (Self::GreenBowcaster, true) => "w_lfire_pb_bc1",
        }
    }

    /// Verified retail KOTOR II WAV resrefs `(shot_sound, heavy_shot_sound, impact_sound, pitch_cents)`.
    /// Every sound resref is verified present in retail KOTOR II `sounds.bif` / `ammunitiontypes.2da`.
    #[inline]
    pub const fn default_sounds(self) -> (&'static str, &'static str, &'static str, i16) {
        match self {
            Self::RedBlaster => ("cb_sh_blast1", "cb_sh_pwrblast1", "cb_ht_blastleth1", 0),
            Self::GreenBowcaster => ("cb_sh_medbl1", "cb_sh_pwrblast1", "cb_ht_medblleth1", -14),
            Self::YellowMiningLaser => ("cb_sh_medbl1", "cb_sh_pwrblast1", "cb_ht_medblleth1", 22),
            Self::BlueIon => ("cb_sh_medbl1", "cb_sh_pwrblast1", "cb_ht_medblleth1", 8),
            Self::WhiteDisruptor => ("cb_sh_hvybl1", "cb_sh_pwrblast1", "cb_ht_hvyblleth1", 4),
            Self::SonicWave => ("cb_sh_sonbl1", "cb_sh_pwrblast2", "cb_ht_hvyblleth1", 0),
        }
    }

    /// Classifies a weapon's authentic projectile color/shape from `ammunition_type`, `base_item`, and tag/name.
    pub fn classify(ammunition_type: u8, base_item: u32, tag_or_name: &str) -> Self {
        let lo = tag_or_name.to_ascii_lowercase();
        if lo.contains("mining")
            || lo.contains("minelaser")
            || lo.contains("mnglsr")
            || lo.contains("drdlsr")
        {
            return Self::YellowMiningLaser;
        }
        if ammunition_type == 5
            || base_item == 19
            || lo.contains("bowcast")
            || lo.contains("crossbow")
            || lo.contains("xbow")
        {
            return Self::GreenBowcaster;
        }
        if ammunition_type == 4 || matches!(base_item, 17 | 22) || lo.contains("sonic") {
            return Self::SonicWave;
        }
        if ammunition_type == 2 || matches!(base_item, 15 | 18) || lo.contains("ion") {
            return Self::BlueIon;
        }
        if ammunition_type == 3
            || matches!(base_item, 16 | 21 | 24)
            || lo.contains("disrupt")
            || lo.contains("dsrpt")
        {
            return Self::WhiteDisruptor;
        }
        Self::RedBlaster
    }
}

/// Snapshot of an equipped weapon in `tsl-sim` for Redeemed real-time combat sync.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SimWeaponInfo {
    /// `baseitems.2da` row (`u32::MAX` when unarmed / no weapon equipped).
    pub base_item: u32,
    pub tag: String,
    /// `baseitems.2da` `WeaponWield` column (`4` = Pistol, `5` = Blaster Rifle / Carbine, `6` = Repeating Blaster).
    pub wield_type: u8,
    /// `baseitems.2da` `AmmunitionType` column (`1` Blaster, `2` Ion, `3` Disruptor, `4` Sonic, `5` Bowcaster).
    pub ammunition_type: u8,
    /// Resolved authentic bolt color, shape & audio archetype.
    pub bolt_style: WeaponBoltStyle,
    /// Verified `ammunitiontypes.2da` standard projectile model resref (`model0`, e.g. `w_laserfire_r`).
    pub bolt_model: String,
    /// Verified `ammunitiontypes.2da` heavy projectile model resref (`model1`, e.g. `w_lfire_pb_r1`).
    pub heavy_bolt_model: String,
    /// Verified `ammunitiontypes.2da` standard fire SFX resref (`shotsound0`).
    pub shot_sound: String,
    /// Verified `ammunitiontypes.2da` heavy fire SFX resref (`shotsound1`).
    pub heavy_shot_sound: String,
    /// Verified `ammunitiontypes.2da` impact SFX resref (`impactsound0`).
    pub impact_sound: String,
    /// Pitch offset in hundredths (`-14` => `-0.14` for Bowcaster, `+22` => `+0.22` for Mining Laser).
    pub shot_pitch_cents: i16,
    /// Authentic lightsaber base item (`8..=10`: single, double-bladed, short).
    pub is_lightsaber: bool,
    /// Double-bladed lightsaber (`9`) or double-bladed melee weapon (`WeaponWield == 3`).
    pub is_double_bladed: bool,
    /// Ranged blaster / disruptor / sonic / ion pistol, carbine, rifle, or heavy blaster.
    pub is_blaster: bool,
    /// Melee weapon (lightsaber or non-ranged melee weapon).
    pub is_melee: bool,
    /// Item carries a live Keen property (`PROPERTY_KEEN = 0x1c`).
    pub keen: bool,
    /// Authentic `baseitems.2da` `WeaponSize` (`1` Tiny, `2` Small/Balanced, `3` Medium, `4` Large; `0` unset).
    pub weapon_size: u8,
    /// Authentic `baseitems.2da` `FocusFeat` row (`0x20` Pistol, `0x21` Rifle, `0x24` Saber, `0x25` Melee).
    pub focus_feat: u16,
    /// Net weapon attack modifier from live item properties (Enhancement + AttackBonus - penalties).
    pub atk_bonus: i32,
    /// Net weapon average damage modifier from live item properties (Enhancement + avg DamageBonus - penalties).
    pub dmg_bonus: i32,
    /// Authentic `baseitems.2da` `NumDice` (e.g. `1` for blaster/vibroblade, `2` for lightsaber).
    pub num_dice: u8,
    /// Authentic `baseitems.2da` `DieToRoll` (e.g. `6` mining laser/pistol, `8` rifle/lightsaber, `10` repeater/double saber).
    pub die_to_roll: u8,
    /// Authentic `baseitems.2da` `CritThreat` (`1` = 20, `2` = 19-20, `3` = 18-20; doubled by Keen).
    pub crit_threat: u8,
    /// Authentic `baseitems.2da` `CritHitMult` (`2` or `3`).
    pub crit_mult: u8,
    /// Flat weapon damage modifier from live Enhancement (`kind == 5`) minus DamagePenalty (`kind == 15`).
    pub flat_dmg_bonus: i32,
    /// Minimum rolled damage from live `DamageBonus` (`kind == 11`) properties (`iprp_damagecost.2da`).
    pub bonus_dmg_min: i32,
    /// Maximum rolled damage from live `DamageBonus` (`kind == 11`) properties (`iprp_damagecost.2da`).
    pub bonus_dmg_max: i32,
    /// Minimum Ion `DamageBonus` (`kind == 11, subtype == 9`) — doubles against droids per KOTOR II rules!
    pub ion_bonus_min: i32,
    /// Maximum Ion `DamageBonus` (`kind == 11, subtype == 9`) — doubles against droids per KOTOR II rules!
    pub ion_bonus_max: i32,
}

/// Snapshot of an equipped personal energy/melee shield (forearm armband or droid shield)
/// for always-on force-field absorption in Redeemed real-time combat.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SimEquippedShield {
    /// Equipment slot bitmask (`0x80` Left Arm, `0x100` Right Arm, or droid utility slot).
    pub slot: u32,
    pub resref: String,
    pub name: String,
    pub spell_id: u16,
    /// Remaining item charges / uses (`>= 1`).
    pub charges: u32,
    /// Damage absorbed per charge from `forceshields.2da` (e.g. `40` Energy Shield, `80` Arkanian, `100` Echani).
    pub absorb_per_charge: i32,
    /// Authentic KOTOR II `visualeffects.2da` persistent force-field row (`2040..=2048`).
    pub vfx_id: u16,
    pub absorbs_energy: bool,
    pub absorbs_melee: bool,
}

/// Resolves KOTOR II `forceshields.2da` `(absorb_hp_per_charge, vfx_id, absorbs_energy, absorbs_melee)`
/// for a `CastSpell` (`PropertyName == 10`) shield ability subtype (`spells.2da`).
pub fn shield_spec_for_spell(spell_id: u16) -> Option<(i32, u16, bool, bool)> {
    match spell_id {
        99 => Some((40, 2040, true, false)),   // Energy Shield (VFX_DUR_SHIELD_BLUE_01)
        100 => Some((50, 2044, true, false)),  // Sith Energy Shield (VFX_DUR_SHIELD_GREEN_01)
        101 => Some((80, 2045, true, false)),  // Arkanian Energy Shield (VFX_DUR_SHIELD_RED_01)
        102 => Some((100, 2041, true, false)), // Echani Shield (VFX_DUR_SHIELD_BLUE_02)
        103 => Some((50, 2047, false, true)),  // Mandalorian Melee Shield (VFX_DUR_SHIELD_CHROME_01)
        104 => Some((70, 2048, true, true)),   // Mandalorian Power Shield (VFX_DUR_SHIELD_CHROME_02)
        105 => Some((130, 2042, true, false)), // Echani Dueling Shield (VFX_DUR_SHIELD_BLUE_03)
        106 => Some((200, 2043, true, false)), // Yusanis's Dueling Shield (VFX_DUR_SHIELD_BLUE_04)
        107 => Some((170, 2046, true, false)), // Verpine Prototype Shield (VFX_DUR_SHIELD_RED_02)
        110 => Some((50, 2045, true, false)),  // Droid Energy Shield I
        111 => Some((70, 2045, true, false)),  // Droid Energy Shield II
        112 => Some((100, 2045, true, false)), // Droid Energy Shield III
        113 => Some((60, 2040, true, false)),  // Droid Enviro Shield I
        114 => Some((80, 2040, true, false)),  // Droid Enviro Shield II
        115 => Some((110, 2040, true, false)), // Droid Enviro Shield III
        132 => Some((20, 2045, true, false)),  // Heat Shield
        257 => Some((90, 2046, true, true)),   // Drexl / Full Shield
        _ => None,
    }
}

impl SimWeaponInfo {
    /// Empty-hand / unarmed weapon descriptor (`1d4`, threat 20, x2).
    pub fn unarmed() -> Self {
        Self {
            base_item: u32::MAX,
            num_dice: 1,
            die_to_roll: 4,
            crit_threat: 1,
            crit_mult: 2,
            ..Self::default()
        }
    }

    /// True when this descriptor carries real `baseitems.2da` damage dice (`num_dice > 0 && die_to_roll > 0`).
    pub fn has_dice(&self) -> bool {
        self.num_dice > 0 && self.die_to_roll > 0
    }

    /// Authentic KOTOR II weapon critical threat width (`1` = 20, `2` = 19-20, `3` = 18-20; doubled by Keen).
    pub fn effective_crit_threat(&self) -> u8 {
        let base = self.crit_threat.max(1);
        if self.keen { base.saturating_mul(2) } else { base }
    }

    /// Authentic KOTOR II weapon critical damage multiplier (`2` or `3`).
    pub fn effective_crit_mult(&self) -> u8 {
        self.crit_mult.max(2)
    }

    /// Returns `(min_dmg, max_dmg)` for this weapon's base dice + live item upgrade properties
    /// (adding KOTOR II's bonus Ion damage vs droids when `is_droid_target` is true).
    pub fn damage_range(&self, is_droid_target: bool) -> (i32, i32) {
        let base_lo = i32::from(self.num_dice);
        let base_hi = i32::from(self.num_dice) * i32::from(self.die_to_roll);
        let (extra_ion_lo, extra_ion_hi) = if is_droid_target && self.ion_bonus_max > 0 {
            (self.ion_bonus_min, self.ion_bonus_max)
        } else {
            (0, 0)
        };
        let lo = (base_lo + self.flat_dmg_bonus + self.bonus_dmg_min + extra_ion_lo).max(1);
        let hi = (base_hi + self.flat_dmg_bonus + self.bonus_dmg_max + extra_ion_hi).max(lo);
        (lo, hi)
    }

    /// Rolls authentic KOTOR II weapon damage within `[min_dmg..=max_dmg]` using `num_dice`d`die_to_roll`
    /// plus live upgrade property dice (`bonus_dmg_min..=bonus_dmg_max`), flat enhancement, and Ion bonus vs droids.
    /// Returns `(rolled, min_dmg, max_dmg)`.
    pub fn roll_damage(&self, seed: u32, is_droid_target: bool) -> (i32, i32, i32) {
        let (lo, hi) = self.damage_range(is_droid_target);
        let mut s = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let mut next_u32 = || {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            s >> 16
        };
        let mut rolled = self.flat_dmg_bonus;
        let sides = u32::from(self.die_to_roll);
        if sides > 0 {
            for _ in 0..self.num_dice {
                rolled += ((next_u32() % sides) + 1) as i32;
            }
        }
        if self.bonus_dmg_max > self.bonus_dmg_min {
            let span = (self.bonus_dmg_max - self.bonus_dmg_min + 1) as u32;
            rolled += self.bonus_dmg_min + (next_u32() % span) as i32;
        } else {
            rolled += self.bonus_dmg_min;
        }
        if is_droid_target && self.ion_bonus_max > 0 {
            if self.ion_bonus_max > self.ion_bonus_min {
                let span = (self.ion_bonus_max - self.ion_bonus_min + 1) as u32;
                rolled += self.ion_bonus_min + (next_u32() % span) as i32;
            } else {
                rolled += self.ion_bonus_min;
            }
        }
        (rolled.clamp(lo, hi), lo, hi)
    }

    /// True for single-ended polearms (`Wookie_Warblade` row 79, `Force_Pike` row 93)
    /// that share KOTOR II's `WIELD_DOUBLE` (`3`) column yet only carry ONE forward cutting/thrusting head.
    #[inline]
    pub fn is_single_ended_polearm(&self) -> bool {
        if matches!(self.base_item, 79 | 93) {
            return true;
        }
        let lo = self.tag.to_ascii_lowercase();
        lo.contains("forcepike") || lo.contains("force_pike") || lo.contains("warblade")
    }

    /// True for 1H Stun Batons (`baseitems.2da` row `1`, `weaponwield = 1`).
    #[inline]
    pub fn is_stun_baton(&self) -> bool {
        self.base_item == 1 || (self.is_melee && self.wield_type == 1)
    }

    /// True for short 1H blades (`Short_Sword` row `4`, `Vibro_Blade` row `5`).
    #[inline]
    pub fn is_short_blade(&self) -> bool {
        matches!(self.base_item, 4 | 5)
    }

    /// True for heavy 1H battleaxes (`Gammorean_Battleaxe` row `80`).
    #[inline]
    pub fn is_battleaxe(&self) -> bool {
        if self.base_item == 80 {
            return true;
        }
        let lo = self.tag.to_ascii_lowercase();
        lo.contains("waraxe") || lo.contains("battleaxe")
    }

    /// Pitch offset applied to weapon fire SFX (`shot_pitch_cents * 0.01`).
    #[inline]
    pub fn shot_pitch_offset(&self) -> f32 {
        f32::from(self.shot_pitch_cents) * 0.01
    }

    /// Resolved authentic fire sound resref (never empty — falls back cleanly to `bolt_style`).
    #[inline]
    pub fn effective_shot_sound(&self, heavy: bool) -> &str {
        let s = if heavy {
            self.heavy_shot_sound.as_str()
        } else {
            self.shot_sound.as_str()
        };
        if !s.is_empty() {
            s
        } else {
            let (sh, hvy, _, _) = self.bolt_style.default_sounds();
            if heavy { hvy } else { sh }
        }
    }

    /// Resolved authentic impact sound resref (never empty — falls back cleanly to `bolt_style`).
    #[inline]
    pub fn effective_impact_sound(&self) -> &str {
        if !self.impact_sound.is_empty() {
            self.impact_sound.as_str()
        } else {
            self.bolt_style.default_sounds().2
        }
    }

    /// Resolved authentic projectile model resref (`model0` / `model1`).
    #[inline]
    pub fn effective_bolt_model(&self, heavy: bool) -> &str {
        let m = if heavy {
            self.heavy_bolt_model.as_str()
        } else {
            self.bolt_model.as_str()
        };
        if !m.is_empty() {
            m
        } else {
            self.bolt_style.default_bolt_model(heavy)
        }
    }

    /// True for Shoto / Short Lightsabers (`baseitems.2da` row `10`).
    #[inline]
    pub fn is_short_lightsaber(&self) -> bool {
        self.base_item == 10
    }

    /// True when this weapon qualifies as a KOTOR II **balanced off-hand weapon** (reduces main-hand
    /// Two-Weapon Fighting penalty by `+2`, matching `tsl_rules::combat::two_weapon_penalty`:
    /// double-bladed weapons OR Small/Tiny `WeaponSize <= 2` such as Short Lightsaber, Short Sword,
    /// Vibroblade, Stun Baton, and Hold-Out Blaster).
    #[inline]
    pub fn is_balanced_offhand(&self) -> bool {
        if self.is_double_bladed {
            return true;
        }
        if self.weapon_size > 0 {
            return self.weapon_size <= 2;
        }
        if matches!(self.base_item, 1 | 4 | 5 | 10 | 14) {
            return true;
        }
        let lo = self.tag.to_ascii_lowercase();
        lo.contains("short")
            || lo.contains("shoto")
            || lo.contains("dagger")
            || lo.contains("holdout")
            || lo.contains("hold_out")
            || lo.contains("compact")
            || lo.contains("balanced")
    }

    /// Extracts weapon classification, authentic `baseitems.2da` damage dice/crit specs,
    /// and live item-property damage ranges from a `tsl-world` item.
    pub fn from_item(item: &tsl_world::Item, rules: Option<&tsl_world::tables::RuleTables>) -> Self {
        let base_def = rules.and_then(|rt| rt.base_items.get(item.base_item as usize));
        let wield_type = base_def.map_or_else(
            || match item.base_item {
                1 => 1,
                2..=5 | 8 | 10 | 80 => 2,
                0 | 6 | 7 | 9 | 78 | 79 | 93 => 3,
                12..=17 => 4,
                18..=22 | 77 => 5,
                23 | 24 => 6,
                _ => 0,
            },
            |b| b.wield as u8,
        );
        let is_lightsaber = matches!(item.base_item, 8..=10);
        let is_double_bladed = item.base_item == 9
            || base_def.is_some_and(|b| b.wield == tsl_rules::combat::WIELD_DOUBLE)
            || (base_def.is_none() && matches!(item.base_item, 0 | 6 | 7 | 78 | 79 | 93));
        let is_blaster = if let Some(b) = base_def {
            b.ranged > 0 && matches!(b.wield, 4..=6)
        } else {
            matches!(item.base_item, 12..=24 | 77)
        };
        let is_melee = !is_blaster
            && (is_lightsaber
                || base_def.is_some_and(|b| b.ranged == 0 && matches!(b.wield, 1..=3))
                || (base_def.is_none() && matches!(item.base_item, 0..=10 | 78..=84 | 93)));

        // Authentic `baseitems.2da` dice & crit specs (with vanilla fallbacks when tables are absent in unit tests).
        let (fb_dice, fb_die, fb_threat, fb_mult) = match item.base_item {
            8 => (2u8, 8u8, 2u8, 2u8),            // Single Lightsaber (2-16, 19-20 x2)
            9 => (2, 10, 2, 2),                   // Double-Bladed Lightsaber (2-20, 19-20 x2)
            10 => (2, 6, 2, 2),                   // Short Lightsaber (2-12, 19-20 x2)
            0 | 4 => (1, 6, 1, 2),                // Quarterstaff / Short Sword (1-6, 20 x2)
            1 => (1, 6, 1, 2),                    // Stun Baton (1-6 fallback, 20 x2)
            2 => (1, 12, 1, 2),                   // Long Sword (1d12, 20 x2)
            3 | 6 | 93 => (2, 6, 2, 2),           // Vibrosword / Double-Bladed Sword / Force Pike (2d6)
            5 => (1, 10, 2, 2),                   // Vibro Blade (1d10, 19-20 x2)
            7 => (2, 8, 2, 2),                    // Vibro Double-Blade (2d8, 19-20 x2)
            78 => (1, 8, 1, 2),                   // Ghaffi Stick (1d8, 20 x2)
            79 => (1, 10, 1, 2),                  // Wookiee Warblade (1d10, 20 x2)
            80 => (1, 12, 1, 2),                  // Gamorrean Battleaxe (1d12, 20 x2)
            14 => (1, 4, 1, 2),                   // Holdout Blaster (1-4, 20 x2)
            12 | 15 | 16 => (1, 6, 1, 2),         // Blaster / Sonic / Ion Pistol (1-6, 20 x2)
            13 => (1, 8, 1, 2),                   // Heavy Blaster (1-8, 20 x2)
            17 => (1, 6, 3, 2),                   // Disruptor Pistol (1-6, 18-20 x2)
            18 | 19 | 20 | 21 | 77 => (1, 8, 1, 2), // Blaster Carbine / Rifle / Ion Rifle / Bowcaster (1-8, 20 x2)
            22 => (1, 8, 3, 2),                   // Disruptor Rifle (1-8, 18-20 x2)
            23 | 24 => (1, 10, 1, 2),             // Repeating Blasters (1-10, 20 x2)
            _ if is_blaster => (1, 6, 1, 2),
            _ if is_melee => (1, 6, 2, 2),
            _ => (1, 4, 1, 2),                    // Unarmed (1-4, 20 x2)
        };
        let num_dice = base_def.map(|b| b.num_dice).filter(|&v| v > 0).unwrap_or(fb_dice);
        let die_to_roll = base_def.map(|b| b.die).filter(|&v| v > 0).unwrap_or(fb_die);
        let crit_threat = base_def.map(|b| b.critical_threat).filter(|&v| v > 0).unwrap_or(fb_threat);
        let crit_mult = base_def.map(|b| b.critical_multiplier).filter(|&v| v > 0).unwrap_or(fb_mult);
        let weapon_size = base_def.map(|b| b.size).filter(|&v| v > 0).unwrap_or_else(|| match item.base_item {
            1 | 4 | 5 | 10 | 14 => 2,
            2 | 3 | 8 | 12 | 13 | 15..=17 | 80 => 3,
            0 | 6 | 7 | 9 | 18..=24 | 77..=79 | 93 => 4,
            _ => 0,
        });
        let focus_feat = base_def.map(|b| b.focus_feat).filter(|&v| v > 0).unwrap_or_else(|| match item.base_item {
            12..=17 => 0x20,
            18..=24 | 77 => 0x21,
            8..=10 => 0x24,
            0..=7 | 78..=80 | 93 => 0x25,
            _ => 0,
        });

        let melee_cost = |cost_value: u16| -> i32 {
            rules
                .and_then(|rt| rt.combat.melee_cost.as_ref())
                .and_then(|t| t.int_entry(cost_value as i32, b"Value").0)
                .unwrap_or(cost_value as i32)
        };
        // Exact `CSWSItem::GetPropertyDamageRange` over `iprp_damagecost.2da`:
        // NumDice not found -> (v, v); NumDice == 0 -> (1, v); else (NumDice, NumDice * Die).
        let damage_range_cost = |cost_value: u16| -> (i32, i32) {
            let Some(t) = rules.and_then(|rt| rt.combat.damage_cost.as_ref()) else {
                let v = cost_value as i32;
                return (v, v);
            };
            let (dice_opt, found) = t.int_entry(cost_value as i32, b"NumDice");
            if !found {
                let v = cost_value as i32;
                return (v, v);
            }
            let dice = dice_opt.unwrap_or(0);
            if dice <= 0 {
                let v = cost_value as i32;
                return (if v > 0 { 1 } else { 0 }, v);
            }
            let die = t.int_entry(cost_value as i32, b"Die").0.unwrap_or(0);
            if die > 0 {
                (dice, dice.saturating_mul(die))
            } else {
                (dice, dice)
            }
        };

        let mut keen = false;
        let mut atk_bonus = 0i32;
        let mut flat_dmg_bonus = 0i32;
        let mut bonus_dmg_min = 0i32;
        let mut bonus_dmg_max = 0i32;
        let mut ion_bonus_min = 0i32;
        let mut ion_bonus_max = 0i32;
        let has_parsed_props = !item.properties[0].is_empty() || !item.properties[1].is_empty();
        if has_parsed_props {
            for p in item.properties[0].iter().chain(item.properties[1].iter()) {
                let live = p.upgrade_type == 0xff
                    || ((1u32 << (p.upgrade_type & 31)) & item.upgrades) != 0;
                if !live {
                    continue;
                }
                if p.kind == tsl_rules::combat::PROPERTY_KEEN {
                    keen = true;
                }
                match p.kind {
                    5 => {
                        let v = melee_cost(p.cost_value);
                        atk_bonus += v;
                        flat_dmg_bonus += v;
                    }
                    38 => atk_bonus += melee_cost(p.cost_value),
                    8 | 41 => atk_bonus -= melee_cost(p.cost_value),
                    11 => {
                        let (lo, hi) = damage_range_cost(p.cost_value);
                        bonus_dmg_min += lo;
                        bonus_dmg_max += hi;
                        if p.subtype == 9 {
                            ion_bonus_min += lo;
                            ion_bonus_max += hi;
                        }
                    }
                    15 => flat_dmg_bonus -= p.cost_value as i32,
                    _ => {}
                }
            }
        } else {
            for entry in &item.property_entries {
                let kind = entry[0] as u16;
                let subtype = entry[1] as u16;
                let cost_value = entry[3] as u16;
                let upgrade_type = entry[8] as u8;
                let live = upgrade_type == 0xff
                    || ((1u32 << (upgrade_type & 31)) & item.upgrades) != 0;
                if !live {
                    continue;
                }
                if kind == tsl_rules::combat::PROPERTY_KEEN {
                    keen = true;
                }
                match kind {
                    5 => {
                        let v = melee_cost(cost_value);
                        atk_bonus += v;
                        flat_dmg_bonus += v;
                    }
                    38 => atk_bonus += melee_cost(cost_value),
                    8 | 41 => atk_bonus -= melee_cost(cost_value),
                    11 => {
                        let (lo, hi) = damage_range_cost(cost_value);
                        bonus_dmg_min += lo;
                        bonus_dmg_max += hi;
                        if subtype == 9 {
                            ion_bonus_min += lo;
                            ion_bonus_max += hi;
                        }
                    }
                    15 => flat_dmg_bonus -= cost_value as i32,
                    _ => {}
                }
            }
        }

        let ammunition_type = base_def
            .map(|b| b.ammunition_type)
            .filter(|&a| a > 0)
            .unwrap_or_else(|| match item.base_item {
                12 | 13 | 14 | 20 | 23 | 77 => 1,
                15 | 18 => 2,
                16 | 21 | 24 => 3,
                17 | 22 => 4,
                19 => 5,
                _ => 0,
            });
        let tag_str = String::from_utf8_lossy(&item.object.tag).into_owned();
        let bolt_style = WeaponBoltStyle::classify(ammunition_type, item.base_item, &tag_str);
        let ammo_str = |col: &[u8]| -> Option<String> {
            if ammunition_type == 0 {
                return None;
            }
            let tbl = rules.and_then(|rt| rt.combat.ammunition_types.as_ref())?;
            let (raw, found) = tbl.string_entry(ammunition_type as i32, col);
            if !found {
                return None;
            }
            let s = String::from_utf8_lossy(&raw).trim().to_ascii_lowercase();
            (!s.is_empty() && s != "****").then_some(s)
        };
        let (def_shot, def_heavy, def_imp, mut shot_pitch_cents) = bolt_style.default_sounds();
        // Give Heavy Blasters / Rifles / Repeaters meatier authentic vanilla SFX even on row-1 red ammo!
        let class_shot_override: Option<&'static str> = if bolt_style == WeaponBoltStyle::RedBlaster {
            match item.base_item {
                13 | 20 | 77 => Some("cb_sh_medbl1"),
                23 | 24 => Some("cb_sh_hvybl1"),
                _ => None,
            }
        } else {
            None
        };
        if bolt_style == WeaponBoltStyle::RedBlaster {
            shot_pitch_cents = match item.base_item {
                14 => 10,  // Hold-Out Blaster: crisp higher snap
                13 => -4,  // Heavy Blaster: deeper punch
                20 | 77 => -6, // Carbine / Rifle
                23 | 24 => -10, // Repeating Blaster
                _ => 0,
            };
        }
        let bolt_model = ammo_str(b"model0")
            .unwrap_or_else(|| bolt_style.default_bolt_model(false).to_string());
        let heavy_bolt_model = ammo_str(b"model1")
            .unwrap_or_else(|| bolt_style.default_bolt_model(true).to_string());
        let shot_sound = if let Some(ov) = class_shot_override {
            ov.to_string()
        } else if bolt_style == WeaponBoltStyle::YellowMiningLaser {
            def_shot.to_string()
        } else {
            ammo_str(b"shotsound0").unwrap_or_else(|| def_shot.to_string())
        };
        let heavy_shot_sound = ammo_str(b"shotsound1").unwrap_or_else(|| def_heavy.to_string());
        let impact_sound = ammo_str(b"impactsound0").unwrap_or_else(|| def_imp.to_string());

        let dmg_bonus = flat_dmg_bonus + (bonus_dmg_min + bonus_dmg_max) / 2;
        Self {
            base_item: item.base_item,
            tag: tag_str,
            wield_type,
            ammunition_type,
            bolt_style,
            bolt_model,
            heavy_bolt_model,
            shot_sound,
            heavy_shot_sound,
            impact_sound,
            shot_pitch_cents,
            is_lightsaber,
            is_double_bladed,
            is_blaster,
            is_melee,
            keen,
            weapon_size,
            focus_feat,
            atk_bonus,
            dmg_bonus,
            num_dice,
            die_to_roll,
            crit_threat,
            crit_mult,
            flat_dmg_bonus,
            bonus_dmg_min,
            bonus_dmg_max,
            ion_bonus_min,
            ion_bonus_max,
        }
    }
}

/// Reference to a live party companion in the simulation and scene.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SimCompanionRef {
    pub sim_id: u32,
    pub scene_inst: Option<usize>,
    pub tag: String,
    pub name: String,
    pub is_ranged: bool,
    /// Ranged weapon stance classification (`0 = melee/unarmed`, `1 = single pistol`, `2 = dual pistols`, `3 = rifle/heavy`).
    pub ranged_wield: u8,
    /// Authentic ranged projectile style & SFX from the companion's equipped ranged weapon.
    pub weapon_bolt_style: WeaponBoltStyle,
    /// Live HP / Max HP / FP in `tsl-sim` (supports Force Chain Heal sync between Exile <-> Kreia).
    pub current_hp: i16,
    pub max_hp: i16,
    pub current_fp: i16,
    /// Live Max FP in `tsl-sim` (supports Redeemed `JediSupportAiController` FP ratio checks).
    pub max_fp: i16,
    /// Live KOTOR II `AIState` (`9` Aggressive, `11` Ranged, `12` Stationary, `13` Jedi Support / Grenadier).
    pub ai_state: u8,
    /// Live KOTOR II alignment (`0..=100`, `50` = neutral) for Force power cost scaling.
    pub alignment: u8,
    /// True when the companion's equipped torso armor in slot `0x02` restricts armor-forbidden Force powers.
    pub armor_restricts_force: bool,
    /// Known Force powers (`spells.2da` IDs) for `JediSupportAiController` (`AISTATE = 13`).
    pub known_powers: Vec<u16>,
}

/// Reference to a live hostile creature in the simulation and scene (beasts, droids, humanoids, Sith).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SimHostileRef {
    pub sim_id: u32,
    pub scene_inst: Option<usize>,
    pub tag: String,
    pub name: String,
    pub max_hp: i32,
    /// Live hit points in `tsl-sim` (`current_hit_points()`), enabling script-driven heals
    /// (e.g. Darth Sion's 4-phase resurrections, healing droids) to sync cleanly into Redeemed Combat.
    pub current_hp: i32,
    pub is_humanoid: bool,
    pub is_droid: bool,
    pub is_beast: bool,
    pub wields_saber: bool,
    pub wields_blaster: bool,
    /// True when the creature holds a non-lightsaber melee weapon (vibroblade, vibrosword, staff, axe, pike).
    pub wields_melee: bool,
    /// True when the melee weapon is two-handed / double-bladed (quarterstaff, vibro-double-blade, force pike).
    pub wields_double_melee: bool,
    /// Authentic ranged projectile style & SFX for this hostile's equipped blaster/laser/crossbow/sonic weapon.
    pub weapon_bolt_style: WeaponBoltStyle,
    /// Active personal energy shield absorption HP equipped on this hostile (`0` if none).
    pub equipped_shield_hp: i32,
    /// True when this hostile's equipped personal shield absorbs energy/blaster bolts.
    pub equipped_shield_absorbs_energy: bool,
    /// Authoritative KOTOR II Armor Class (`10 + natural_ac + armor + DEX_mod`) for d20 To-Hit!
    pub ac: i32,
    /// Authoritative KOTOR II Attack Bonus (`BAB + max(STR/DEX)_mod`) for enemy d20 strikes!
    pub attack_bonus: i32,
    /// Authoritative KOTOR II total creature level (`sum(classes.level)`), `0` if unspecified.
    pub level: i32,
    /// True when a closed door or room wall blocks line of sight between the PC and this hostile.
    pub los_blocked: bool,
    /// True when `c.object.min_one_hp != 0` (scripted boss yields, surrenders, multi-phase transitions).
    pub min_one_hp: bool,
    /// True when `c.object.plot != 0` (invulnerable plot actor).
    pub is_plot: bool,
    /// True for stationary defense turrets (`C_Turret01/02/03/01b` or zero-walk droids): never moves or slides!
    pub is_turret: bool,
    /// True for Darth Traya's floating lightsabers (`C_Lightsaber`, `904mal`/`907mal`).
    pub is_floating_saber: bool,
    /// Lowercase `appearance.2da` `RACE` model name (e.g. `"c_turret01"`, `"c_lightsaber"`, `"c_condrdm"`).
    pub model_name: String,
}

/// Oriented closed-door collision slab in exact door-local coordinates (extracted from ONLY the
/// closed `.dwk` `meshes[0]` + `d.orientation_quaternion`), so angled doors (e.g. `203tel` ±60°
/// hexagonal apartment doors `d_apartmentc1`, `adoor_intro`, `apartment_falt`) never bloat into
/// huge axis-aligned force fields blocking vestibule approaches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClosedDoorObb {
    /// World-space door origin (`d.object.position()`).
    pub center: [f32; 3],
    /// Cosine of the door's world Z rotation (matching `tsl_walkmesh::Placement`).
    pub cos_yaw: f32,
    /// Sine of the door's world Z rotation (matching `tsl_walkmesh::Placement`).
    pub sin_yaw: f32,
    /// Closed door leaf minimum bounds in door-local space (including `.dwk` mesh offset).
    pub local_min: [f32; 3],
    /// Closed door leaf maximum bounds in door-local space (including `.dwk` mesh offset).
    pub local_max: [f32; 3],
}

impl ClosedDoorObb {
    /// Constructs an axis-aligned world-space door box (`center = [0, 0, 0]`, `yaw = 0`).
    #[inline]
    pub fn from_aabb(min: [f32; 3], max: [f32; 3]) -> Self {
        Self {
            center: [0.0, 0.0, 0.0],
            cos_yaw: 1.0,
            sin_yaw: 0.0,
            local_min: min,
            local_max: max,
        }
    }

    /// Constructs an oriented door slab from world center, Z-axis yaw in radians, and local bounds.
    #[inline]
    pub fn from_center_yaw_extents(
        center: [f32; 3],
        yaw_rad: f32,
        local_min: [f32; 3],
        local_max: [f32; 3],
    ) -> Self {
        let (sin_yaw, cos_yaw) = yaw_rad.sin_cos();
        Self { center, cos_yaw, sin_yaw, local_min, local_max }
    }

    /// False for uninitialized / zero-footprint dummy boxes.
    #[inline]
    pub fn is_valid(&self) -> bool {
        let dx = (self.local_max[0] - self.local_min[0]).abs();
        let dy = (self.local_max[1] - self.local_min[1]).abs();
        !(dx < 1e-4
            && dy < 1e-4
            && self.center[0].abs() < 1e-4
            && self.center[1].abs() < 1e-4
            && self.local_min[0].abs() < 1e-4
            && self.local_min[1].abs() < 1e-4)
    }

    /// World-space `[min_z, max_z]` covered by this closed door leaf.
    #[inline]
    pub fn world_z_bounds(&self) -> (f32, f32) {
        (self.center[2] + self.local_min[2], self.center[2] + self.local_max[2])
    }

    /// Transforms a world XY point into door-local XY coordinates (`R^T * (p - center)`).
    #[inline]
    pub fn world_to_local_xy(&self, p: glam::Vec2) -> glam::Vec2 {
        let dx = p.x - self.center[0];
        let dy = p.y - self.center[1];
        glam::Vec2::new(dx * self.cos_yaw + dy * self.sin_yaw, -dx * self.sin_yaw + dy * self.cos_yaw)
    }

    /// Transforms a door-local XY point back into world XY coordinates (`center + R * lp`).
    #[inline]
    pub fn local_to_world_xy(&self, lp: glam::Vec2) -> glam::Vec2 {
        glam::Vec2::new(
            self.center[0] + lp.x * self.cos_yaw - lp.y * self.sin_yaw,
            self.center[1] + lp.x * self.sin_yaw + lp.y * self.cos_yaw,
        )
    }

    /// Rotates a door-local XY direction/normal into world XY coordinates (`R * ln`).
    #[inline]
    pub fn local_dir_to_world_xy(&self, ln: glam::Vec2) -> glam::Vec2 {
        glam::Vec2::new(ln.x * self.cos_yaw - ln.y * self.sin_yaw, ln.x * self.sin_yaw + ln.y * self.cos_yaw)
    }

    /// Transforms a world 3D point into door-local 3D coordinates.
    #[inline]
    pub fn world_to_local_3d(&self, p: glam::Vec3) -> glam::Vec3 {
        let dx = p.x - self.center[0];
        let dy = p.y - self.center[1];
        let dz = p.z - self.center[2];
        glam::Vec3::new(dx * self.cos_yaw + dy * self.sin_yaw, -dx * self.sin_yaw + dy * self.cos_yaw, dz)
    }

    /// Rotates a door-local 3D direction/normal into world 3D coordinates.
    #[inline]
    pub fn local_dir_to_world_3d(&self, ln: glam::Vec3) -> glam::Vec3 {
        glam::Vec3::new(
            ln.x * self.cos_yaw - ln.y * self.sin_yaw,
            ln.x * self.sin_yaw + ln.y * self.cos_yaw,
            ln.z,
        )
    }
}

/// Extracts exact oriented closed-door slabs (`ClosedDoorObb`) for all currently closed doors
/// (`d.open_state == 0 && d.current_open_state == 0`) from ONLY their closed `.dwk` (`meshes[0]`)
/// and exact `d.orientation_quaternion`, falling back to `StaticBox` only when `meshes[0]` is absent.
pub fn extract_closed_door_obbs<W>(area: &tsl_sim::Area<W>) -> Vec<ClosedDoorObb> {
    let mut out = Vec::new();
    for sb in &area.statics {
        let Some(tsl_sim::Thing::Door(d)) = area.objects.get(&tsl_world::ObjectId(sb.id)) else {
            continue;
        };
        if d.open_state != 0 || d.current_open_state != 0 {
            continue;
        }
        if let Some(tsl_sim::area::ObjectWalkmesh::Door(meshes)) = area.walkmeshes.get(&tsl_world::ObjectId(sb.id))
            && let Some(bwm) = meshes[0].as_ref()
            && !bwm.in_world_space()
            && !bwm.vertices.is_empty()
        {
            let mut lmin = [f32::INFINITY; 3];
            let mut lmax = [f32::NEG_INFINITY; 3];
            for &v in &bwm.vertices {
                for axis in 0..3 {
                    let c = v[axis] + bwm.position[axis];
                    lmin[axis] = lmin[axis].min(c);
                    lmax[axis] = lmax[axis].max(c);
                }
            }
            if lmin[0].is_finite() && lmax[0].is_finite() {
                let [qw, qx, qy, qz] = d.orientation_quaternion.map(f32::from_bits);
                let (cos_yaw, sin_yaw) = if qw == 1.0 || qw == -1.0 {
                    (1.0f32, 0.0f32)
                } else {
                    // Exact match to `tsl_walkmesh::mesh::rotate` X-axis world projection.
                    let c = 1.0 - 2.0 * (qz * qz + qy * qy);
                    let s = 2.0 * (qw * qz + qx * qy);
                    let len = (c * c + s * s).sqrt();
                    if len > 1e-5 { (c / len, s / len) } else { (1.0, 0.0) }
                };
                out.push(ClosedDoorObb {
                    center: d.object.position(),
                    cos_yaw,
                    sin_yaw,
                    local_min: lmin,
                    local_max: lmax,
                });
                continue;
            }
        }
        out.push(ClosedDoorObb::from_aabb(sb.min, sb.max));
    }
    out
}

/// World-space 2D/3D solid collision obstacle extracted from a blocking placeable's `.pwk`
/// walkmesh (e.g., Telos Force Cages `plc_fccage2`/`plc_fccagea`, desks, consoles, crates, pillars).
/// Preserves exact hollow/curved `.pwk` footprints via world-space XY triangles plus a 3D broad-phase AABB.
#[derive(Clone, Debug, PartialEq)]
pub struct SimSolidObstacle {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub tris: Vec<([f32; 2], [f32; 2], [f32; 2])>,
}

/// Extracts exact world-space `.pwk` solid placeable collision obstacles from a live `tsl-sim` area,
/// skipping loot body bags, corpses, destroyed non-containers, and empty walkmeshes (`PLC_Invis`).
pub fn extract_solid_placeable_obstacles<W>(area: &tsl_sim::Area<W>) -> Vec<SimSolidObstacle> {
    let mut out = Vec::new();
    for sb in &area.statics {
        let Some(tsl_sim::Thing::Placeable(p)) = area.objects.get(&tsl_world::ObjectId(sb.id)) else {
            continue;
        };
        let is_corpse_bag = p.is_body_bag != 0
            || p.is_corpse != 0
            || p.object.tag.eq_ignore_ascii_case(b"bodybag")
            || p.template.starts_with(b"plc_corpse")
            || p.template.starts_with(b"invis_corpse");
        let is_destroyed_non_container =
            p.object.current_hit_points() <= 0 && p.object.plot == 0 && p.has_inventory == 0;
        if is_corpse_bag || is_destroyed_non_container {
            continue;
        }
        let Some(tsl_sim::area::ObjectWalkmesh::Placeable(Some(bwm))) =
            area.walkmeshes.get(&tsl_world::ObjectId(sb.id))
        else {
            continue;
        };
        if bwm.faces.is_empty() || bwm.vertices.is_empty() {
            continue;
        }
        // Exact 1:1 parity with `tsl_sim::area::Area::walkmesh_clear`: placeable walkmeshes
        // are ALWAYS rotated by `p.orientation_quaternion` (populated by GIT bearing / SetOrientation).
        let orientation = p.orientation_quaternion.map(f32::from_bits);
        let placement = tsl_walkmesh::Placement {
            position: p.object.position(),
            offset: bwm.position,
            orientation,
        };
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        let mut tris = Vec::with_capacity(bwm.faces.len());
        for &[i0, i1, i2] in &bwm.faces {
            let (Some(&v0), Some(&v1), Some(&v2)) = (
                bwm.vertices.get(i0 as usize),
                bwm.vertices.get(i1 as usize),
                bwm.vertices.get(i2 as usize),
            ) else {
                continue;
            };
            let w0 = placement.to_world(v0);
            let w1 = placement.to_world(v1);
            let w2 = placement.to_world(v2);
            for w in [w0, w1, w2] {
                for axis in 0..3 {
                    min[axis] = min[axis].min(w[axis]);
                    max[axis] = max[axis].max(w[axis]);
                }
            }
            let a = [w0[0], w0[1]];
            let b = [w1[0], w1[1]];
            let c = [w2[0], w2[1]];
            let ab_sq = (b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2);
            let bc_sq = (c[0] - b[0]).powi(2) + (c[1] - b[1]).powi(2);
            let ca_sq = (a[0] - c[0]).powi(2) + (a[1] - c[1]).powi(2);
            if ab_sq.max(bc_sq).max(ca_sq) > 1e-6 {
                tris.push((a, b, c));
            }
        }
        if !tris.is_empty() && min[0].is_finite() && max[0].is_finite() {
            out.push(SimSolidObstacle { min, max, tris });
        }
    }
    out
}

/// Authoritative snapshot of the controlled PC, active companions, and live area hostiles from `tsl-sim`.
#[derive(Clone, Debug, PartialEq)]
pub struct SimPartySnapshot {
    pub pc_id: u32,
    /// Lowercase-able object tag of the currently controlled party member (e.g. `"kreia"`, `"atton"`, `""`).
    pub pc_tag: String,
    /// Display name of the currently controlled party member (e.g. "T3-M4", "HK-47", "Exile").
    pub pc_name: String,
    /// Living `ObjectId` of the main player character (the Exile, `party.npcs[i] == -1`) when alive
    /// in the active area (enables canonical KOTOR II Force Chain buff replication with Kreia).
    pub exile_sim_id: Option<u32>,
    /// True when the currently controlled party member is a droid (`race == 5`, e.g. T3-M4, HK-47, G0-T0, Remote).
    pub pc_is_droid: bool,
    /// True when `tsl-sim` has `min_one_hp != 0` on the controlled PC (e.g. non-lethal Handmaiden / Battle Circle sparring).
    pub pc_min_one_hp: bool,
    /// True when `tsl-sim` reports active combat (controlled PC executing a hostile attack/combat round
    /// or a live area hostile actively engaged in combat against the party).
    pub pc_in_sim_combat: bool,
    /// Live movement rate multiplier from `tsl-sim` (`1.0` normal, `1.5` Force Speed, `<1.0` Force Slow).
    pub pc_movement_rate: f32,
    /// Real medical / antidote / stim / repair items: `(resref_lowercase, display_name, icon_resref_lowercase, count)`.
    pub pc_medical_items: Vec<(String, String, String, u32)>,
    /// Real mines / traps in party inventory: `(resref_lowercase, display_name, icon_resref_lowercase, count)`.
    pub pc_mine_items: Vec<(String, String, String, u32)>,
    /// Real thrown grenades in party inventory: `(resref_lowercase, display_name, icon_resref_lowercase, count)`.
    pub pc_grenade_items: Vec<(String, String, String, u32)>,
    /// True when the controlled PC has a Wrist Launcher (`baseitems.2da` row `91`) equipped on a forearm (`0x80`/`0x100`).
    pub pc_wrist_launcher_equipped: bool,
    /// Real Wrist Launcher rockets & darts in party inventory (`baseitems.2da` row `92`): `(resref_lowercase, display_name, icon_resref_lowercase, count)`.
    pub pc_rocket_items: Vec<(String, String, String, u32)>,
    /// Currently equipped personal energy/melee shield (Left/Right Arm or Droid Utility) with `>= 1` charge.
    pub pc_equipped_shield: Option<SimEquippedShield>,
    /// True while KOTOR II Stealth Mode (`perception.stealth_mode != 0`) is active on the controlled PC.
    pub pc_stealth_active: bool,
    /// True when the controlled PC has the Stealth Run feat (`0xc5`).
    pub pc_stealth_run: bool,
    /// Effective Stealth skill total (`ranks + DEX mod`) for stealth attack checks.
    pub pc_stealth_skill: i32,
    /// Current `CANDEROUS_CUR_IMPLANT` global (`1..=4`, or `0` if not Mandalore / lacks feat `0xcb`).
    pub pc_mandalore_implant: i8,
    /// True once the Mandalorian Wars Tactical Holoprojector plot beat (`PR_INT_COMBAT > 0`) is unlocked.
    pub tactical_int_combat: bool,
    /// True while a 1v1 Galactic Unarmed Fighting Circuit bout (Iron-Knuckle Torv, etc.) is active
    /// so party companions do not interfere unless it is a team fight.
    pub solo_ring_bout: bool,
    /// True strictly while a live 1v1 Galactic Unarmed Fighting Circuit cage match
    /// (`Torv`, `Vexx`, `Tala`, `Korr`, `Sera`, `Krag`, `Vorgath`) is active — strictly `false`
    /// during the Polar Plateau Vision so cage matches ban Force powers while Polar Vision keeps them!
    pub unarmed_ring_bout: bool,
    /// True strictly when a `207tel` Fight Dojo Party Relay bout is active (`PR_UFC_RLY_MASK & 0x40 != 0`),
    /// distinguishing multi-fighter relay bouts from single-fighter cage matches where companions wait outside!
    pub telos_relay_bout: bool,
    /// True while the Exile is inside the Telos Polar Plateau (`261tel`) "White Silence" solo vision
    /// (`PR_DISTURB_261TEL == 2`): enforces 1-on-1 unarmed combat while keeping ALL Force powers & FP!
    pub polar_vision_active: bool,
    /// Authoritative KOTOR II player base Armor Class (`10 + natural_ac + armor + DEX_mod`).
    pub pc_ac: i32,
    /// Oriented closed-door slabs (`ClosedDoorObb`) of all currently closed doors in the area
    /// (`d.open_state == 0 && d.current_open_state == 0`), matching exact `.dwk` leaf orientation.
    pub closed_door_boxes: Vec<ClosedDoorObb>,
    /// World-space `.pwk` collision obstacles for solid blocking placeables (Telos Force Cages,
    /// consoles, desks, pillars, crates), preventing enemies/player/companions from clipping into them.
    pub solid_placeable_obstacles: Vec<SimSolidObstacle>,
    /// Ability scores in GFF order: `[STR, DEX, INT, WIS, CON, CHA]`.
    pub abilities: [u8; 6],
    /// Total character level across all active class slots.
    pub level: u8,
    /// `(class_id, class_level)` pairs for active class slots.
    pub classes: Vec<(u8, u8)>,
    /// All granted feats, combining BOTH `rules.feats` AND `rules.bonus_feats` (deduplicated).
    pub feats: Vec<u16>,
    /// All known Force powers across all `rules.classes[i].known[0]` (deduplicated).
    pub known_powers: Vec<u16>,
    /// Alignment value (`0..=100`, where `50` is neutral, `>50` light, `<50` dark).
    pub good_evil: u8,
    /// Exile-only live Undivided alignment tier (`0..=2`, `0` for companions/droids).
    pub pc_undivided_tier: u8,
    /// Exile-only live `PR_UND_PRESTIGE` (`1..=4`, `0` for none/companions/droids).
    pub pc_undivided_prestige: u8,
    /// True when `abilities[5]` already has Base Undivided CHA (`+1`/`+3`) applied by `window.rs`.
    pub pc_balance_cha_preapplied: bool,
    pub max_hp: i16,
    pub current_hp: i16,
    pub max_fp: i16,
    pub current_fp: i16,
    /// Authoritative KOTOR II Gameplay Difficulty (`server.rules.difficulty`: `0 = Easy`, `1 = Normal`, `2 = Difficult`).
    pub vanilla_difficulty: u8,
    /// Exact slot `0x02` torso armor `ForbidItemMask` bit (`0` = Jedi robes / Miner Uniform / unarmored,
    /// `0x01..=0x20` = armor class 4..9 / flight suit, Entry #144). Never inferred from AC!
    pub pc_armor_item_mask: u32,
    /// Live saved Combo Builder custom chain loadout (`PR_CMB_*` `Image::extended` keys, Entry #129).
    pub custom_combo_loadout: Option<crate::gui_combo_builder::ComboLoadout>,
    pub main_weapon: SimWeaponInfo,
    pub off_weapon: Option<SimWeaponInfo>,
    pub companions: Vec<SimCompanionRef>,
    pub hostiles: Vec<SimHostileRef>,
}

impl Default for SimPartySnapshot {
    fn default() -> Self {
        Self {
            pc_id: 0,
            pc_tag: String::new(),
            pc_name: String::new(),
            exile_sim_id: None,
            pc_is_droid: false,
            pc_min_one_hp: false,
            pc_in_sim_combat: false,
            pc_movement_rate: 1.0,
            pc_medical_items: Vec::new(),
            pc_mine_items: Vec::new(),
            pc_grenade_items: Vec::new(),
            pc_wrist_launcher_equipped: false,
            pc_rocket_items: Vec::new(),
            pc_equipped_shield: None,
            pc_stealth_active: false,
            pc_stealth_run: false,
            pc_stealth_skill: 0,
            pc_mandalore_implant: 0,
            tactical_int_combat: false,
            solo_ring_bout: false,
            unarmed_ring_bout: false,
            telos_relay_bout: false,
            polar_vision_active: false,
            pc_ac: 10,
            closed_door_boxes: Vec::new(),
            solid_placeable_obstacles: Vec::new(),
            abilities: [0; 6],
            level: 0,
            classes: Vec::new(),
            feats: Vec::new(),
            known_powers: Vec::new(),
            good_evil: 0,
            pc_undivided_tier: 0,
            pc_undivided_prestige: 0,
            pc_balance_cha_preapplied: false,
            max_hp: 0,
            current_hp: 0,
            max_fp: 0,
            current_fp: 0,
            vanilla_difficulty: 1,
            pc_armor_item_mask: 0,
            custom_combo_loadout: None,
            main_weapon: SimWeaponInfo::default(),
            off_weapon: None,
            companions: Vec::new(),
            hostiles: Vec::new(),
        }
    }
}

/// Adapter exposing a `tsl-sim` [`tsl_sim::server::Server`]'s area objects to KOTOR II faction reputation checks.
struct ServerFactionObjects<'a>(&'a tsl_sim::server::Server);

impl tsl_nwscript::commands::factions::Objects for ServerFactionObjects<'_> {
    fn exists(&self, id: u32) -> Option<bool> {
        Some(self.0.area.as_ref().is_some_and(|a| a.get(tsl_world::ObjectId(id)).is_some()))
    }

    fn creator(&self, id: u32) -> Option<Option<u32>> {
        let thing = self.0.area.as_ref().and_then(|a| a.get(tsl_world::ObjectId(id)));
        Some(match thing {
            Some(tsl_sim::Thing::AreaOfEffect(a)) => Some(a.creator),
            _ => None,
        })
    }

    fn faction(&self, id: u32) -> Option<Option<i32>> {
        let thing = self.0.area.as_ref().and_then(|a| a.get(tsl_world::ObjectId(id)));
        Some(match thing {
            Some(tsl_sim::Thing::Creature(c)) => Some(c.data.stats.faction as i32),
            Some(tsl_sim::Thing::Door(d)) => Some(d.faction as i32),
            Some(tsl_sim::Thing::Encounter(e)) => Some(e.faction as i32),
            Some(tsl_sim::Thing::Placeable(p)) => Some(p.faction as i32),
            Some(tsl_sim::Thing::Trigger(t)) => Some(t.faction as i32),
            _ => None,
        })
    }

    fn creature(&self, id: u32) -> Option<Option<bool>> {
        let c = self.0.area.as_ref().and_then(|a| a.creature(tsl_world::ObjectId(id)));
        Some(c.map(|cr| cr.data.party_member != 0 || self.0.party.creatures.contains(&id)))
    }

    fn faction_holder(&self, id: u32) -> Option<bool> {
        let thing = self.0.area.as_ref().and_then(|a| a.get(tsl_world::ObjectId(id)));
        Some(matches!(
            thing,
            Some(
                tsl_sim::Thing::Door(_)
                    | tsl_sim::Thing::Encounter(_)
                    | tsl_sim::Thing::Placeable(_)
                    | tsl_sim::Thing::Trigger(_)
            )
        ))
    }
}

fn server_rules_context(server: &tsl_sim::server::Server) -> tsl_world::rules_view::RulesServer {
    use tsl_nwscript::commands::globals;
    let pc_level = globals::name_arg("G_PC_LEVEL").map(|n| server.globals.get(&n, globals::Kind::Number));
    tsl_world::rules_view::RulesServer {
        pc_level,
        client_party: server.party.creatures.clone(),
        difficulty: server.rules.difficulty as u32,
        rand_seed: server.rand_seed,
        effect_counter: server.effect_counter,
        played_npc: server.party.table.as_ref().and_then(|t| i32::try_from(t.controlled_npc).ok()).unwrap_or(-1),
        sanctuary: server.sanctuary.clone(),
        module: server.module.id,
        world_time: server.clock.world_time().unwrap_or((0, 0)),
        timer: tsl_rules::world_timer::WorldTimer {
            ms_per_day: server.clock.day_ms,
            seconds_per_day: server.clock.day_seconds,
        },
        npc_factions: Some(server.factions.count),
        balance_cha_bonus: tsl_sim::undivided::active_exile_balance_cha_bonus(server),
        undivided_prestige_bonus: tsl_sim::undivided_prestige::active_exile_prestige_mastery_bonus(server),
        ..Default::default()
    }
}

fn cached_talk_table(game: &std::path::Path) -> Option<Arc<tsl_world::talk::TalkTable>> {
    use std::sync::{Mutex, OnceLock};
    if game.as_os_str().is_empty() {
        return None;
    }
    static CACHE: OnceLock<Mutex<Option<(std::path::PathBuf, Option<Arc<tsl_world::talk::TalkTable>>)>>> = OnceLock::new();
    let mut guard = CACHE.get_or_init(|| Mutex::new(None)).lock().ok()?;
    if let Some((cached_dir, cached_table)) = guard.as_ref()
        && cached_dir == game
    {
        return cached_table.clone();
    }
    let loaded = std::fs::read(game.join("dialog.tlk"))
        .ok()
        .map(|bytes| Arc::new(tsl_world::talk::TalkTable::new(bytes, None)));
    *guard = Some((game.to_path_buf(), loaded.clone()));
    loaded
}

fn strip_kotor_brace_comments(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth = 0usize;
    for ch in raw.chars() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_string()
}

fn creature_display_name(server: &tsl_sim::server::Server, c: &tsl_world::Creature, id: u32) -> String {
    use tsl_world::loc::{NoTalk, Talk};
    let talk_arc = cached_talk_table(&server.game);
    let talk: &dyn Talk = match talk_arc.as_deref() {
        Some(t) => t,
        None => &NoTalk,
    };
    let mut first = c.stats.first_name.clone();
    let first_str = strip_kotor_brace_comments(&tsl_dialogue::text::display(&first.get_string(0, 0, talk)));
    let mut last = c.stats.last_name.clone();
    let last_str = strip_kotor_brace_comments(&tsl_dialogue::text::display(&last.get_string(0, 0, talk)));
    let full = match (first_str.is_empty(), last_str.is_empty()) {
        (false, false) => format!("{first_str} {last_str}"),
        (false, true) => first_str,
        (true, false) => last_str,
        (true, true) => String::new(),
    };
    if !full.is_empty() {
        return full;
    }
    let tag = String::from_utf8_lossy(&c.object.tag).trim().to_string();
    if !tag.is_empty() { tag } else { format!("{id:#x}") }
}

fn item_display_name(server: &tsl_sim::server::Server, it: &tsl_world::Item, fallback_tag: &str) -> String {
    use tsl_world::loc::{NoTalk, Talk};
    let talk_arc = cached_talk_table(&server.game);
    let talk: &dyn Talk = match talk_arc.as_deref() {
        Some(t) => t,
        None => &NoTalk,
    };
    let mut loc = it.localized_name.clone();
    let name = strip_kotor_brace_comments(&tsl_dialogue::text::display(&loc.get_string(0, 0, talk)));
    if !name.is_empty() {
        name
    } else {
        fallback_tag.to_string()
    }
}

/// Computes an item's authentic KOTOR II lowercase icon resref matching `menu_data::item_icon`
/// (`CSWSItem::GetIcon` / `CSWBaseItem::GetIconResRef`: `"i" + itemclass + "_" + variation`),
/// falling back cleanly when `baseitems.2da` is absent or `itemclass` is empty.
fn item_icon_resref(server: &tsl_sim::server::Server, it: &tsl_world::Item, fallback: &str) -> String {
    use tsl_world::rules::{Table, int_value, string_or};
    let rules = &server.rules;
    let row = it.base_item as i32;
    let (class, found) = string_or(rules, Table::BaseItems, row, "itemclass", b"");
    if found && !class.is_empty() {
        let class = String::from_utf8_lossy(&class).trim().to_ascii_lowercase();
        if !class.is_empty() && class != "****" {
            let model_type = int_value(rules, Table::BaseItems, row, "modeltype").unwrap_or(0);
            let variation = if model_type == 0 { it.model_variation } else { it.texture_variation } as i16;
            if int_value(rules, Table::BaseItems, row, "genderspecific").unwrap_or(0) != 0 {
                return format!("i{class}_m_{variation:03}");
            }
            return format!("i{class}_{variation:03}");
        }
    }
    fallback.to_string()
}

fn accumulate_item_stack(
    list: &mut Vec<(String, String, String, u32)>,
    resref: String,
    display: String,
    icon_resref: String,
    count: u32,
) {
    if let Some(existing) = list.iter_mut().find(|(r, _, _, _)| *r == resref) {
        existing.3 = existing.3.saturating_add(count);
        if existing.2.is_empty() && !icon_resref.is_empty() {
            existing.2 = icon_resref;
        }
    } else {
        list.push((resref, display, icon_resref, count));
    }
}

/// Scans the party's live `tsl-sim` inventory for species-aware medical/consumable items
/// (`pc_medical_items`), mine/trap kits (`pc_mine_items`), and thrown grenades (`pc_grenade_items`).
fn collect_party_consumables(
    server: &tsl_sim::server::Server,
    pc: &tsl_world::Creature,
    pc_is_droid: bool,
) -> (
    Vec<(String, String, String, u32)>,
    Vec<(String, String, String, u32)>,
    Vec<(String, String, String, u32)>,
) {
    use tsl_world::rules::{Table, int_value};
    let has_tables = server.rules.rule_tables.is_some();
    let mut seen_ids: HashSet<u32> = HashSet::new();
    let mut meds: Vec<(String, String, String, u32)> = Vec::new();
    let mut stims: Vec<(String, String, String, u32)> = Vec::new();
    let mut mines: Vec<(String, String, String, u32)> = Vec::new();
    let mut grenades: Vec<(String, String, String, u32)> = Vec::new();

    fn active_prop<'a>(
        it: &'a tsl_world::Item,
        kind: u16,
    ) -> Option<&'a tsl_world::properties::ItemProperty> {
        it.properties.iter().flatten().find(|p| {
            p.kind == kind
                && (p.upgrade_type == 0xff
                    || (1u32.wrapping_shl(u32::from(p.upgrade_type) & 31) & it.upgrades) != 0)
        })
    }

    for it in server.party.items.iter().chain(pc.inventory.iter()) {
        if !seen_ids.insert(it.object.id.0) {
            continue;
        }
        if (it.flags & tsl_world::item::flags::DELETING) != 0 || it.stack_size == 0 || it.object.plot != 0 {
            continue;
        }
        let resref = String::from_utf8_lossy(&it.object.tag).trim().to_ascii_lowercase();
        if resref.is_empty() {
            continue;
        }
        let count = it.stack_size.max(1);
        let itemtype_opt = int_value(&server.rules, Table::BaseItems, it.base_item as i32, "itemtype");
        let itemtype = itemtype_opt.unwrap_or(0);
        let equipable_slots = int_value(&server.rules, Table::BaseItems, it.base_item as i32, "equipableslots").unwrap_or(0);

        // 1. Mines / Trap Kits (`items(2)`, ItemType 0x1c).
        let is_mine = if itemtype_opt.is_some() {
            itemtype == 0x1c && active_prop(it, 0x2e).is_none_or(|p| p.useable & 0xff != 0)
        } else {
            resref.starts_with("g_i_trapkit")
                || active_prop(it, 0x2e).is_some_and(|p| p.useable & 0xff != 0)
        };
        if is_mine {
            let name = item_display_name(server, it, &resref);
            let icon = item_icon_resref(server, it, "ii_trapkit_001");
            accumulate_item_stack(&mut mines, resref, name, icon, count);
            continue;
        }

        // 1b. Thrown Grenades (`baseitems.2da` ItemType 6 -> rows 25..=34 and 97: Frag, Stun,
        // Thermal Detonator, Poison, Flash, Sonic, Adhesive, CryoBan, Fire/Plasma, Ion).
        // When `baseitems.2da` is absent (synthetic unit-test servers where `Item::new` defaults
        // `base_item` to 30), classify purely by tag so default items aren't mistaken for Sonic Grenades.
        let is_grenade = if let Some(v) = itemtype_opt {
            v == 6
        } else {
            resref.starts_with("g_w_fraggren")
                || resref.starts_with("g_w_stungren")
                || resref.starts_with("g_w_thermldet")
                || resref.starts_with("g_w_poisngren")
                || resref.starts_with("g_w_flashgren")
                || resref.starts_with("g_w_sonicgren")
                || resref.starts_with("g_w_sonicdet")
                || resref.starts_with("g_w_adhsvgren")
                || resref.starts_with("g_w_cryobgren")
                || resref.starts_with("g_w_firegren")
                || resref.starts_with("g_w_plasmagren")
                || resref.starts_with("g_w_iongren")
                || resref.contains("gren")
                || resref.contains("thermldet")
        };
        if is_grenade {
            let name = item_display_name(server, it, &resref);
            let name_lo = name.to_ascii_lowercase();
            let fallback_icon = if resref.contains("ion") || name_lo.contains("ion") || it.base_item == 34 {
                "iw_iongren_001"
            } else if resref.contains("sonic") || name_lo.contains("sonic") || matches!(it.base_item, 30 | 97) {
                "iw_sonicgren_001"
            } else if resref.contains("cryo") || name_lo.contains("cryo") || it.base_item == 32 {
                "iw_cryobgren_001"
            } else if resref.contains("fire") || resref.contains("plasma") || name_lo.contains("plasma") || it.base_item == 33 {
                "iw_firegren_001"
            } else if resref.contains("therm") || name_lo.contains("therm") || it.base_item == 27 {
                "iw_thermdet_001"
            } else if resref.contains("pois") || name_lo.contains("pois") || it.base_item == 28 {
                "iw_poisngren_001"
            } else if resref.contains("adhsv") || resref.contains("adhes") || name_lo.contains("adhes") || it.base_item == 31 {
                "iw_adhsvgren_001"
            } else if resref.contains("flash") || name_lo.contains("flash") || it.base_item == 29 {
                "iw_flashgren_001"
            } else if resref.contains("stun") || resref.contains("concuss") || name_lo.contains("concuss") || it.base_item == 26 {
                "iw_stungren_001"
            } else {
                "iw_fraggren_001"
            };
            let icon = item_icon_resref(server, it, fallback_icon);
            accumulate_item_stack(&mut grenades, resref, name, icon, count);
            continue;
        }

        // 2. Species-aware Medical / Repair / Antidote / Stimulant consumables.
        let is_droid_repair_tag = matches!(
            resref.as_str(),
            "g_i_medeqpmnt04" | "g_i_medeqpmnt05" | "g_i_medeqpmnt06" | "g_i_medeqpmnt07"
        ) || resref.contains("repair")
            || resref.contains("constr");

        if pc_is_droid {
            // Droids ONLY see Repair Kits & Construction Kits (ItemType 0x1a).
            let is_repair = if has_tables {
                itemtype == 0x1a && active_prop(it, 10).is_none_or(|p| p.useable & 0xff != 0)
            } else {
                is_droid_repair_tag
            };
            if is_repair {
                let name = item_display_name(server, it, &resref);
                let icon = item_icon_resref(server, it, "ii_drdrepeqp_001");
                accumulate_item_stack(&mut meds, resref, name, icon, count);
            }
            continue;
        }

        // Non-droids: exclude droid repair kits, worn shields/armbands/belts, grenades, and probes/spikes.
        if (has_tables && itemtype == 0x1a) || (!has_tables && is_droid_repair_tag) {
            continue;
        }
        let is_stim_tag = resref.starts_with("g_i_adrnaline")
            || resref.starts_with("g_i_cmbtstim")
            || resref.contains("stim")
            || resref.contains("adrenal");

        let is_organic_med = if has_tables {
            matches!(itemtype, 0x19 | 0x2d | 0x2f) && active_prop(it, 10).is_none_or(|p| p.useable & 0xff != 0)
        } else {
            matches!(
                resref.as_str(),
                "g_i_medeqpmnt01" | "g_i_medeqpmnt02" | "g_i_medeqpmnt03" | "g_i_medeqpmnt08"
            ) || resref.contains("medpac")
                || resref.contains("antidote")
                || resref.contains("lifesup")
        };
        if is_organic_med {
            let name = item_display_name(server, it, &resref);
            let fallback_icon = if is_stim_tag {
                "ii_adrnaline_001"
            } else if resref == "g_i_medeqpmnt08" || resref.contains("antidote") {
                "ii_medeqpmnt_004"
            } else {
                "ii_medeqpmnt_001"
            };
            let icon = item_icon_resref(server, it, fallback_icon);
            if is_stim_tag {
                accumulate_item_stack(&mut stims, resref, name, icon, count);
            } else {
                accumulate_item_stack(&mut meds, resref, name, icon, count);
            }
            continue;
        }

        // Loose self-targeted stimulants (`items(4)`, CastSpell with ItemTargeting == 1, not worn/equippable).
        let is_stimulant = if has_tables {
            equipable_slots == 0
                && !matches!(itemtype, 0xc | 0xd | 0x14 | 0x1a | 0x1b | 0x1c | 6 | 0x31)
                && !resref.contains("shield")
                && !resref.contains("probe")
                && active_prop(it, 10).is_some_and(|p| {
                    (p.useable & 0xff != 0)
                        && server
                            .rules
                            .rule_tables
                            .as_ref()
                            .and_then(|t| t.level_rules.as_ref())
                            .and_then(|l| l.spells.get(p.subtype as usize))
                            .is_some_and(|s| s.item_targeting == 1)
                })
        } else {
            is_stim_tag
        };
        if is_stimulant {
            let name = item_display_name(server, it, &resref);
            let icon = item_icon_resref(server, it, "ii_adrnaline_001");
            accumulate_item_stack(&mut stims, resref, name, icon, count);
        }
    }

    meds.extend(stims);
    (meds, mines, grenades)
}

/// Scans the party's live `tsl-sim` inventory for Mira's Wrist Launcher rockets & darts
/// (`baseitems.2da` row `92`, `itemtype == 49`, e.g. `w_rocket` / `g_w_rocket*` / `w_rok*`).
fn collect_party_rockets(
    server: &tsl_sim::server::Server,
    pc: &tsl_world::Creature,
) -> Vec<(String, String, String, u32)> {
    use tsl_world::rules::{Table, int_value};
    let mut seen_ids: HashSet<u32> = HashSet::new();
    let mut rockets: Vec<(String, String, String, u32)> = Vec::new();
    for it in server.party.items.iter().chain(pc.inventory.iter()) {
        if !seen_ids.insert(it.object.id.0) {
            continue;
        }
        if (it.flags & tsl_world::item::flags::DELETING) != 0 || it.stack_size == 0 || it.object.plot != 0 {
            continue;
        }
        let resref = String::from_utf8_lossy(&it.object.tag).trim().to_ascii_lowercase();
        if resref.is_empty() {
            continue;
        }
        let itemtype_opt = int_value(&server.rules, Table::BaseItems, it.base_item as i32, "itemtype");
        let is_rocket = it.base_item == 92
            || itemtype_opt == Some(49)
            || (itemtype_opt.is_none()
                && (resref.starts_with("g_w_rocket")
                    || resref.starts_with("w_rocket")
                    || resref.starts_with("w_rok")
                    || resref.contains("rocket")
                    || resref.contains("kyberdart")
                    || resref.contains("poisondart")
                    || resref.contains("paralyzedart")
                    || resref.contains("tranqdart")));
        if !is_rocket {
            continue;
        }
        let count = it.stack_size.max(1);
        let name = item_display_name(server, it, &resref);
        let icon = item_icon_resref(server, it, "iw_rocket_001");
        accumulate_item_stack(&mut rockets, resref, name, icon, count);
    }
    rockets
}

impl SimPartySnapshot {
    /// Builds a snapshot directly from `tsl-sim`'s [`tsl_sim::server::Server`] and [`Scene`],
    /// matching scene instances by exact object ID, party template tag, or live world position.
    pub fn from_server(
        server: &tsl_sim::server::Server,
        scene: &Scene,
        pc_instance: Option<usize>,
    ) -> Option<Self> {
        Self::from_server_with(server, scene, pc_instance, None, |_| None)
    }

    /// Builds a snapshot from `tsl-sim`'s [`tsl_sim::server::Server`] and [`Scene`], consulting
    /// an optional authoritative `instance_of(sim_id)` map (e.g. `PlaySim::instance_of`) first.
    pub fn from_server_with(
        server: &tsl_sim::server::Server,
        scene: &Scene,
        pc_instance: Option<usize>,
        fallback_pc: Option<u32>,
        instance_of: impl Fn(u32) -> Option<usize>,
    ) -> Option<Self> {
        use tsl_world::ObjectId;
        let area = server.area.as_ref()?;
        let live_creature = |id: u32| {
            id != tsl_nwscript::commands::INVALID
                && id != 0
                && area.creature(ObjectId(id)).is_some()
        };
        let valid = |id: u32| id != tsl_nwscript::commands::INVALID && id != 0;
        let pc_id = server
            .party
            .controlled
            .filter(|&id| live_creature(id))
            .or_else(|| server.party.client_slots.first().copied().filter(|&id| live_creature(id)))
            .or_else(|| fallback_pc.filter(|&id| live_creature(id)))
            .or_else(|| server.party.creatures.first().copied().filter(|&id| live_creature(id)))?;
        let pc = &area.creature(ObjectId(pc_id))?.data;
        let rule_tables = server.rules.rule_tables.as_ref();
        let rules_ctx = rule_tables.map(|_| server_rules_context(server));

        let class_count = (pc.stats.rules.class_count as usize).min(pc.stats.rules.classes.len());
        let mut classes = Vec::with_capacity(class_count);
        let mut level = 0u8;
        for slot in &pc.stats.rules.classes[..class_count] {
            if slot.class != 0xff && slot.level > 0 {
                classes.push((slot.class, slot.level));
                level = level.saturating_add(slot.level);
            }
        }
        if level == 0 {
            level = pc.stats.rules.level_stats.len().min(u8::MAX as usize).max(1) as u8;
        }

        let mut feats = Vec::with_capacity(pc.stats.rules.feats.len() + pc.stats.rules.bonus_feats.len());
        for &f in pc.stats.rules.feats.iter().chain(pc.stats.rules.bonus_feats.iter()) {
            if !feats.contains(&f) {
                feats.push(f);
            }
        }

        let mut known_powers = Vec::new();
        for slot in &pc.stats.rules.classes[..class_count] {
            for &sp in &slot.known[0] {
                if let Ok(id) = u16::try_from(sp)
                    && !known_powers.contains(&id)
                {
                    known_powers.push(id);
                }
            }
        }

        // Build ONE shared RulesView across all area creatures (zero per-hostile ctx clones!).
        let shared_rules_view = rule_tables.zip(rules_ctx.as_ref()).map(|(tables, ctx)| {
            let all_creatures: Vec<&tsl_world::Creature> = area
                .objects
                .values()
                .filter_map(|t| match t {
                    tsl_sim::Thing::Creature(c) => Some(&c.data),
                    _ => None,
                })
                .collect();
            tsl_world::rules_view::RulesView::new(tables, all_creatures, ctx.clone())
        });

        let computed_max_hp = |c: &tsl_world::Creature| -> i32 {
            if let Some(view) = shared_rules_view.as_ref()
                && let Ok(hp) = tsl_rules::creature::max_hit_points_virtual(view, c.object.id, true)
            {
                return i32::from(hp);
            }
            c.object.max_hp as i32
        };

        let max_hp = computed_max_hp(pc).clamp(1, i32::from(i16::MAX)) as i16;
        let current_hp = (pc.object.current_hit_points() as i32)
            .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        let max_fp = if let Some(view) = shared_rules_view.as_ref() {
            tsl_rules::creature::max_force_points(view, pc.object.id)
                .ok()
                .unwrap_or(pc.stats.force_points as i16)
                .max(0)
        } else {
            (pc.stats.force_points as i16).max(0)
        };
        let current_fp = pc.stats.rules.current_force_points.max(0);

        let weapon_in_slot = |c: &tsl_world::Creature, slot: u32| -> Option<SimWeaponInfo> {
            c.equipment
                .iter()
                .find(|(s, _)| *s == slot)
                .map(|(_, item)| SimWeaponInfo::from_item(item, rule_tables))
        };
        let main_weapon = weapon_in_slot(pc, 0x10).unwrap_or_else(SimWeaponInfo::unarmed);
        let off_weapon = weapon_in_slot(pc, 0x20);

        let mut claimed: HashSet<usize> = HashSet::new();
        if let Some(i) = pc_instance {
            claimed.insert(i);
        }
        let mut resolve_inst = |cid: u32, c: &tsl_world::Creature, is_companion: bool| -> Option<usize> {
            if let Some(i) = instance_of(cid) {
                claimed.insert(i);
                return Some(i);
            }
            if let Some(i) = scene.instances.iter().enumerate().find_map(|(i, inst)| {
                (inst.attach.is_none()
                    && !inst.hidden
                    && inst.placed.kind == crate::area::ObjectKind::Creature
                    && !claimed.contains(&i)
                    && inst.placed.object == Some(ObjectId(cid)))
                .then_some(i)
            }) {
                claimed.insert(i);
                return Some(i);
            }
            if is_companion
                && !c.object.tag.is_empty()
                && let Some(i) = scene.instances.iter().enumerate().find_map(|(i, inst)| {
                    (inst.attach.is_none()
                        && !inst.hidden
                        && inst.placed.kind == crate::area::ObjectKind::Creature
                        && !claimed.contains(&i)
                        && inst.placed.template.as_bytes().eq_ignore_ascii_case(&c.object.tag))
                    .then_some(i)
                })
            {
                claimed.insert(i);
                return Some(i);
            }
            let sim_pos = Vec3::from(c.object.position());
            let best = scene
                .instances
                .iter()
                .enumerate()
                .filter(|(i, inst)| {
                    inst.attach.is_none()
                        && !inst.hidden
                        && inst.placed.kind == crate::area::ObjectKind::Creature
                        && !claimed.contains(i)
                })
                .filter_map(|(i, inst)| {
                    let live_d = inst.base.w_axis.truncate().distance(sim_pos);
                    let placed_d = Vec3::from(inst.placed.position).distance(sim_pos);
                    let d = live_d.min(placed_d);
                    (d < 0.75).then_some((i, d))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i);
            if let Some(i) = best {
                claimed.insert(i);
            }
            best
        };

        // Active party companions (excluding the currently controlled PC).
        let mut party_ids: HashSet<u32> = HashSet::new();
        party_ids.insert(pc_id);
        let mut companion_ids: Vec<u32> = Vec::new();
        for &cid in server.party.client_slots.iter().chain(server.party.creatures.iter()) {
            if valid(cid) {
                party_ids.insert(cid);
                if cid != pc_id && !companion_ids.contains(&cid) {
                    companion_ids.push(cid);
                }
            }
        }
        let mut companions = Vec::with_capacity(companion_ids.len());
        // Detect an equipped energy/melee shield (Left Arm `0x80`, Right Arm `0x100`, or droid shield slot).
        let find_equipped_shield = |c: &tsl_world::Creature| -> Option<SimEquippedShield> {
            let mut candidates: Vec<(u8, u32, &tsl_world::Item)> = Vec::new();
            for (slot, it) in &c.equipment {
                if (it.flags & tsl_world::item::flags::DELETING) != 0 {
                    continue;
                }
                let prio = match *slot {
                    0x80 => 0u8,
                    0x100 => 1,
                    _ => 2,
                };
                candidates.push((prio, *slot, it));
            }
            candidates.sort_by_key(|(prio, slot, _)| (*prio, *slot));
            for (_, slot, it) in candidates {
                let resref = String::from_utf8_lossy(&it.object.tag).trim().to_ascii_lowercase();
                let mut found_spell: Option<(u16, (i32, u16, bool, bool))> = None;
                for p in it.properties[0].iter().chain(it.properties[1].iter()) {
                    let live = p.upgrade_type == 0xff
                        || ((1u32 << (p.upgrade_type & 31)) & it.upgrades) != 0;
                    if live && p.kind == 10
                        && let Some(spec) = shield_spec_for_spell(p.subtype)
                    {
                        found_spell = Some((p.subtype, spec));
                        break;
                    }
                }
                let (spell_id, (absorb_per_charge, vfx_id, absorbs_energy, absorbs_melee)) =
                    if let Some(hit) = found_spell {
                        hit
                    } else if matches!(it.base_item, 46 | 75) && resref.contains("shield") {
                        (99, (40, 2040, true, false))
                    } else {
                        continue;
                    };
                let charges = it.charges;
                if charges == 0 {
                    continue;
                }
                let name = item_display_name(server, it, &resref);
                return Some(SimEquippedShield {
                    slot,
                    resref,
                    name,
                    spell_id,
                    charges,
                    absorb_per_charge,
                    vfx_id,
                    absorbs_energy,
                    absorbs_melee,
                });
            }
            None
        };

        for cid in companion_ids {
            let Some(c) = area.creature(ObjectId(cid)) else { continue };
            // Never include dead/downed party members (<= 0 HP) in active combat companions so
            // `step_party_companions` immediately releases `external_control` and keeps them down!
            if c.data.object.current_hit_points() <= 0 {
                continue;
            }
            let main_w = weapon_in_slot(&c.data, 0x10);
            let off_w = weapon_in_slot(&c.data, 0x20);
            let is_ranged = main_w.as_ref().is_some_and(|w| w.is_blaster)
                || off_w.as_ref().is_some_and(|w| w.is_blaster);
            let ranged_wield = if !is_ranged {
                0
            } else if main_w.as_ref().is_some_and(|w| w.is_blaster)
                && off_w.as_ref().is_some_and(|w| w.is_blaster)
            {
                2
            } else if main_w
                .as_ref()
                .is_some_and(|w| w.is_blaster && matches!(w.wield_type, 5 | 6))
            {
                3
            } else {
                1
            };
            let comp_name = creature_display_name(server, &c.data, cid);
            let comp_tag = String::from_utf8_lossy(&c.data.object.tag).into_owned();
            let weapon_bolt_style = main_w
                .as_ref()
                .filter(|w| w.is_blaster)
                .or_else(|| off_w.as_ref().filter(|w| w.is_blaster))
                .map(|w| {
                    if w.bolt_style == WeaponBoltStyle::RedBlaster
                        && (comp_name.to_ascii_lowercase().contains("mining")
                            || comp_tag.to_ascii_lowercase().contains("mining"))
                    {
                        WeaponBoltStyle::YellowMiningLaser
                    } else {
                        w.bolt_style
                    }
                })
                .unwrap_or_else(|| {
                    if c.data.stats.race == 5
                        && (comp_tag.to_ascii_lowercase().contains("t3")
                            || comp_name.to_ascii_lowercase().contains("t3-m4"))
                    {
                        WeaponBoltStyle::YellowMiningLaser
                    } else {
                        WeaponBoltStyle::RedBlaster
                    }
                });
            let comp_cur_hp = (c.data.object.current_hit_points() as i32)
                .clamp(0, i32::from(i16::MAX)) as i16;
            let comp_max_hp = computed_max_hp(&c.data).clamp(1, i32::from(i16::MAX)) as i16;
            let comp_cur_fp = c.data.stats.rules.current_force_points.max(0);
            let comp_max_fp = if let Some(view) = shared_rules_view.as_ref() {
                tsl_rules::creature::max_force_points(view, c.data.object.id)
                    .ok()
                    .unwrap_or(c.data.stats.force_points as i16)
                    .max(comp_cur_fp)
                    .max(0)
            } else {
                (c.data.stats.force_points as i16).max(comp_cur_fp).max(0)
            };
            let comp_ai_state = c.data.stats.ai_state.min(u16::from(u8::MAX)) as u8;
            let comp_alignment = c.data.stats.good_evil.min(100) as u8;
            let comp_class_count =
                (c.data.stats.rules.class_count as usize).min(c.data.stats.rules.classes.len());
            let mut comp_known_powers = Vec::new();
            for slot in &c.data.stats.rules.classes[..comp_class_count] {
                for &sp in &slot.known[0] {
                    if let Ok(id) = u16::try_from(sp)
                        && !comp_known_powers.contains(&id)
                    {
                        comp_known_powers.push(id);
                    }
                }
            }
            let comp_armor_restricts_force = if c.data.stats.race == 5 {
                false
            } else {
                c.data
                    .equipment
                    .iter()
                    .rev()
                    .find(|(slot, _)| *slot == 0x02)
                    .is_some_and(|(_, it)| {
                        let live_item_type = tsl_world::rules::int_value(
                            &server.rules,
                            tsl_world::rules::Table::BaseItems,
                            it.base_item as i32,
                            "itemtype",
                        )
                        .and_then(|v| u8::try_from(v).ok());
                        crate::force_wheel::armor_item_mask_from_base_item(
                            it.base_item,
                            live_item_type,
                        ) != 0
                    })
            };
            companions.push(SimCompanionRef {
                sim_id: cid,
                scene_inst: resolve_inst(cid, &c.data, true),
                tag: comp_tag,
                name: comp_name,
                is_ranged,
                ranged_wield,
                weapon_bolt_style,
                current_hp: comp_cur_hp,
                max_hp: comp_max_hp,
                current_fp: comp_cur_fp,
                max_fp: comp_max_fp,
                ai_state: comp_ai_state,
                alignment: comp_alignment,
                armor_restricts_force: comp_armor_restricts_force,
                known_powers: comp_known_powers,
            });
        }

        // ALL living hostile creatures in the area (humanoids, Sith, droids, AND beasts).
        let mut hostiles = Vec::new();
        let mut hostile_ids: HashSet<u32> = HashSet::new();
        let faction_objects = ServerFactionObjects(server);
        for &oid in &area.list {
            let cid = oid.0;
            if !valid(cid) || cid == pc_id || server.party.creatures.contains(&cid) {
                continue;
            }
            let Some(c) = area.creature(oid) else { continue };
            if c.data.party_member != 0 {
                continue;
            }
            let hp_now = c.data.object.current_hit_points() as i32;
            if hp_now <= 0 {
                continue;
            }
            let is_hostile = if server.factions.count > 0 {
                tsl_nwscript::commands::factions::reputation(
                    &server.factions,
                    &faction_objects,
                    cid,
                    pc_id,
                    -1,
                    0,
                )
                .is_some_and(|r| r <= 10)
            } else {
                matches!(c.data.stats.faction, 1 | 3)
            };
            if !is_hostile {
                continue;
            }
            hostile_ids.insert(cid);
            let main_w = weapon_in_slot(&c.data, 0x10);
            let off_w = weapon_in_slot(&c.data, 0x20);
            let mut wields_saber = main_w.as_ref().is_some_and(|w| w.is_lightsaber)
                || off_w.as_ref().is_some_and(|w| w.is_lightsaber);
            let wields_blaster = main_w.as_ref().is_some_and(|w| w.is_blaster)
                || off_w.as_ref().is_some_and(|w| w.is_blaster);
            let wields_melee = !wields_saber
                && !wields_blaster
                && (main_w.as_ref().is_some_and(|w| w.base_item != u32::MAX)
                    || off_w.as_ref().is_some_and(|w| w.base_item != u32::MAX));
            let wields_double_melee = wields_melee
                && main_w
                    .as_ref()
                    .is_some_and(|w| w.is_double_bladed || matches!(w.base_item, 0 | 6 | 7 | 78 | 79 | 93));
            let is_droid = c.data.stats.race == 5;
            let app_row = c.data.stats.appearance_type as i32;
            let app_col = |col: &str| -> String {
                tsl_world::rules::Rules::string(&server.rules, tsl_world::rules::Table::Appearance, app_row, col)
                    .filter(|(_, found)| *found)
                    .map(|(bytes, _)| String::from_utf8_lossy(&bytes).trim().to_string())
                    .unwrap_or_default()
            };
            let model_type_str = app_col("MODELTYPE").to_ascii_uppercase();
            let model_type = (!model_type_str.is_empty()).then_some(model_type_str);
            let model_name = app_col("RACE").to_ascii_lowercase();
            let app_label = app_col("LABEL").to_ascii_lowercase();
            let walk_dist = app_col("WALKDIST");
            let run_dist = app_col("RUNDIST");
            let zero_move = matches!(walk_dist.as_str(), "0" | "0.0" | "0.00")
                && matches!(run_dist.as_str(), "0" | "0.0" | "0.00");
            let tag_str = String::from_utf8_lossy(&c.data.object.tag).into_owned();
            let tag_lo = tag_str.to_ascii_lowercase();
            let is_turret = model_name.contains("turret")
                || app_label.contains("turret")
                || tag_lo.contains("turret")
                || (is_droid && zero_move);
            let is_floating_saber =
                model_name.contains("c_lightsaber") || app_label.contains("lightsaber_floating");
            if is_floating_saber {
                wields_saber = true;
            }
            let is_humanoid = if is_droid || is_floating_saber {
                false
            } else if let Some(ref mt) = model_type {
                crate::client_anim::humanoid(mt)
            } else {
                c.data.stats.race == 6 || wields_saber || wields_blaster
            };
            let is_beast = !is_droid && !is_humanoid && !is_floating_saber;
            let max_hp = computed_max_hp(&c.data).max(hp_now).max(1);
            let h_dex_mod = ((i32::from(c.data.stats.abilities[1]) - 10).div_euclid(2)).clamp(-3, 12);
            let h_str_mod = ((i32::from(c.data.stats.abilities[0]) - 10).div_euclid(2)).clamp(-3, 12);
            let raw_class_lvl: i32 = c
                .data
                .stats
                .rules
                .classes
                .iter()
                .take(c.data.stats.rules.class_count as usize)
                .map(|cl| i32::from(cl.level))
                .sum::<i32>()
                .max(1);
            // Honor KOTOR II `autobalance.2da` (`MultiplierSet` + `PCLevelAtSpawn`): auto-balanced
            // enemies store `ClassLevel = 1` in `.git` while `tsl_rules::stats::level`,
            // `armor_class`, and `base_attack_bonus` compute their true scaled Telos/Nar Shaddaa/
            // Dxun combat power (e.g. Benok AC 27, Lv 7-8, +11 AB instead of Lv 1 / AC 13 / +1 AB!).
            let h_lvl = shared_rules_view
                .as_ref()
                .and_then(|v| tsl_rules::stats::level(v, oid, false).ok())
                .map(|l| i32::from(l).max(raw_class_lvl))
                .unwrap_or_else(|| {
                    let cr = f32::from_bits(c.data.stats.challenge_rating);
                    let cr_lvl = if cr.is_finite() && cr > 1.0 { cr.round() as i32 } else { 1 };
                    let spawn_lvl = if c.data.multiplier_set != 0 && c.data.pc_level_at_spawn > 0 {
                        ((f32::from(c.data.pc_level_at_spawn) * 0.75).floor() as i32).max(1)
                    } else {
                        1
                    };
                    raw_class_lvl.max(spawn_lvl).max(cr_lvl)
                })
                .clamp(1, 50);
            let h_armor_ac = c
                .data
                .equipment
                .iter()
                .find(|(slot, _)| *slot == 0x02)
                .map_or(0, |(_, it)| i32::from(it.body_variation).clamp(0, 9));
            let fallback_ac = 10 + i32::from(c.data.stats.natural_ac) + h_armor_ac + h_dex_mod.max(0);
            let h_ac = shared_rules_view
                .as_ref()
                .and_then(|v| tsl_rules::creature::armor_class(v, oid).ok())
                .map(i32::from)
                .unwrap_or(fallback_ac)
                .clamp(10, 42);
            let h_atk_stat = if wields_blaster { h_dex_mod } else { h_str_mod.max(h_dex_mod) };
            let h_ab = shared_rules_view
                .as_ref()
                .and_then(|v| tsl_rules::stats::base_attack_bonus(v, oid).ok())
                .map(|bab| (bab as i32) + h_atk_stat)
                .unwrap_or_else(|| (h_lvl * 3) / 4 + h_atk_stat)
                .clamp(1, 40);
            let pc_pos = pc.object.position();
            let h_pos = c.data.object.position();
            let dx = h_pos[0] - pc_pos[0];
            let dy = h_pos[1] - pc_pos[1];
            // Skip expensive full-area walkmesh + 95-placeable LOS raycasts for distant off-room
            // hostiles beyond 28 m (max discovery range is ~22 m) to eliminate frame hitching in
            // dense interior modules like `208tel` Bumani Exchange Corp!
            let los_blocked = if dx * dx + dy * dy > 28.0 * 28.0 {
                true
            } else {
                let pc_eye = [pc_pos[0], pc_pos[1], pc_pos[2] + 1.35];
                let h_eye = [h_pos[0], h_pos[1], h_pos[2] + 1.35];
                tsl_walkmesh::clear_line_of_sight_whole(
                    &area.walkmesh,
                    area,
                    pc_eye,
                    h_eye,
                    vec![pc_id, cid],
                    None,
                    false,
                )
                .map(|los| !los.clear)
                .unwrap_or(false)
            };
            let hostile_name = creature_display_name(server, &c.data, cid);
            let h_name_lo = hostile_name.to_ascii_lowercase();
            let weapon_bolt_style = main_w
                .as_ref()
                .filter(|w| w.is_blaster)
                .or_else(|| off_w.as_ref().filter(|w| w.is_blaster))
                .map(|w| {
                    if w.bolt_style == WeaponBoltStyle::RedBlaster
                        && (tag_lo.contains("mining") || h_name_lo.contains("mining"))
                    {
                        WeaponBoltStyle::YellowMiningLaser
                    } else {
                        w.bolt_style
                    }
                })
                .unwrap_or_else(|| {
                    if is_droid && (tag_lo.contains("mining") || h_name_lo.contains("mining")) {
                        WeaponBoltStyle::YellowMiningLaser
                    } else {
                        WeaponBoltStyle::RedBlaster
                    }
                });
            let hostile_shield = find_equipped_shield(&c.data);
            let (equipped_shield_hp, equipped_shield_absorbs_energy) = hostile_shield
                .map(|sh| (sh.absorb_per_charge, sh.absorbs_energy))
                .unwrap_or((0, false));
            hostiles.push(SimHostileRef {
                sim_id: cid,
                scene_inst: resolve_inst(cid, &c.data, false),
                tag: tag_str,
                name: hostile_name,
                max_hp,
                current_hp: hp_now,
                is_humanoid,
                is_droid,
                is_beast,
                wields_saber,
                wields_blaster,
                wields_melee,
                wields_double_melee,
                weapon_bolt_style,
                equipped_shield_hp,
                equipped_shield_absorbs_energy,
                ac: h_ac,
                attack_bonus: h_ab,
                level: h_lvl,
                los_blocked,
                min_one_hp: c.data.object.min_one_hp != 0,
                is_plot: c.data.object.plot != 0,
                is_turret,
                is_floating_saber,
                model_name,
            });
        }

        // Detect live KOTOR II combat against living hostile creatures (ignoring non-creature
        // targets like bashing a locked footlocker or door, and clearing immediately once all
        // engaged hostiles die):
        // 1. Controlled PC or any living party member has a queued/active combat round, attack
        //    target, or offensive action targeting a living hostile creature (e.g. clicking Attack
        //    on a droid/enemy with the vanilla target reticle!).
        // 2. Controlled PC is flagged `IN_COMBAT (0x520)` with `LAST_HOSTILE (0x17c)` still alive.
        // 3. Any living hostile in the area has entered KOTOR II combat against the party.
        let cfield = |c: &tsl_world::Creature, offset: u16| -> u32 {
            c.combat_round
                .creature_fields
                .iter()
                .find(|f| f.0 == offset)
                .map_or(0, |f| f.1)
        };
        let targets_any = |c: &tsl_world::Creature, targets: &HashSet<u32>| -> bool {
            let round_targets = c
                .combat_round
                .taken
                .iter()
                .chain(c.combat_round.actions.iter())
                .any(|a| targets.contains(&a.target));
            let field_targets = [0x548u16, 0x550u16, 0x568u16]
                .into_iter()
                .any(|off| targets.contains(&cfield(c, off)));
            let queued_attack = server.state(c.object.id.0).is_some_and(|st| {
                st.actions.nodes.iter().any(|n| {
                    matches!(
                        n.kind,
                        tsl_nwscript::commands::actions::kind::ATTACK
                            | tsl_nwscript::commands::actions::kind::CAST_SPELL
                    ) && n.params.iter().any(|p| matches!(p, tsl_sim::actions::Param::Object(t) if targets.contains(t)))
                })
            });
            round_targets || field_targets || queued_attack
        };
        let pc_in_sim_combat = if hostile_ids.is_empty() {
            false
        } else {
            let party_attacking = party_ids.iter().any(|&pid| {
                area.creature(ObjectId(pid)).is_some_and(|m| {
                    (m.data.object.current_hit_points() as i32) > 0 && targets_any(&m.data, &hostile_ids)
                })
            });
            let pc_under_attack = cfield(pc, 0x520) != 0 && hostile_ids.contains(&cfield(pc, 0x17c));
            let hostile_engaging = hostile_ids.iter().any(|&hid| {
                area.creature(ObjectId(hid)).is_some_and(|h| {
                    if targets_any(&h.data, &party_ids) {
                        return true;
                    }
                    if cfield(&h.data, 0x520) != 0 {
                        let atk_target = cfield(&h.data, 0x548);
                        return atk_target == 0
                            || atk_target == tsl_nwscript::commands::INVALID
                            || party_ids.contains(&atk_target);
                    }
                    false
                })
            });
            party_attacking || pc_under_attack || hostile_engaging
        };

        let pc_is_droid = pc.stats.race == 5;
        let pc_name = creature_display_name(server, pc, pc_id);
        let raw_rate = f32::from_bits(pc.effect_fields.movement_rate);
        let rate = if raw_rate.is_finite() && raw_rate > 0.0 { raw_rate } else { 1.0 };
        let quick = feats.contains(&0xc3);
        let pc_movement_rate = tsl_walkmesh::walk::speed_factor(rate, quick);
        let (pc_medical_items, pc_mine_items, pc_grenade_items) = collect_party_consumables(server, pc, pc_is_droid);
        let pc_wrist_launcher_equipped = pc.equipment.iter().any(|(slot, it)| {
            matches!(*slot, 0x80 | 0x100)
                && (it.flags & tsl_world::item::flags::DELETING) == 0
                && (it.base_item == 91 || {
                    let t = String::from_utf8_lossy(&it.object.tag).to_ascii_lowercase();
                    t.contains("wristlnch") || t.contains("wrist_launcher") || t.contains("wrstlnch")
                })
        });
        let pc_rocket_items = collect_party_rockets(server, pc);
        let pc_mandalore_implant = if feats.contains(&0xcb) {
            let raw = tsl_nwscript::commands::globals::name_arg(crate::hud_callbacks::IMPLANT_CURRENT)
                .map_or(0i8, |n| server.globals.get(&n, tsl_nwscript::commands::globals::Kind::Number) as i8);
            if (1..=4).contains(&raw) { raw } else { 1 }
        } else {
            0
        };

        let tactical_int_combat = tsl_nwscript::commands::globals::get_value_number(
            &server.globals,
            tsl_sim::phase_c::GLOBAL_INT_COMBAT.as_bytes(),
        )
        .1 > 0;
        let pc_dex_mod = ((i32::from(pc.stats.abilities[1]) - 10).div_euclid(2)).clamp(-3, 14);
        let pc_armor_ac = pc
            .equipment
            .iter()
            .find(|(slot, _)| *slot == 0x02)
            .map_or(0, |(_, it)| i32::from(it.body_variation).clamp(0, 9));
        let fallback_pc_ac = 10 + i32::from(pc.stats.natural_ac) + pc_armor_ac + pc_dex_mod;
        let pc_ac = shared_rules_view
            .as_ref()
            .and_then(|v| tsl_rules::creature::armor_class(v, ObjectId(pc_id)).ok())
            .map(i32::from)
            .unwrap_or(fallback_pc_ac)
            .clamp(8, 45);
        let closed_door_boxes = extract_closed_door_obbs(area);
        let solid_placeable_obstacles = extract_solid_placeable_obstacles(area);

        let solo_story_duel = hostiles.iter().any(|h| {
            let t = h.tag.to_ascii_lowercase();
            matches!(t.as_str(), "circlemandalorian" | "sisterdojo" | "dojo" | "visasbed" | "visascut" | "pr_261_shadow")
        });
        let unarmed_ring_bout = tsl_sim::phase_a::is_unarmed_ring_bout_in_server(server);
        let telos_relay_bout = unarmed_ring_bout
            && (tsl_nwscript::commands::globals::get_value_number(
                &server.globals,
                tsl_sim::phase_a::GLOBAL_UFC_RLY_MASK.as_bytes(),
            )
            .1
                & 0x40)
                != 0;
        let polar_vision_active = tsl_sim::polar_vision::is_polar_vision_active_in_server(server);

        let pc_stealth_active = server
            .state(pc_id)
            .is_some_and(|s| s.perception.stealth_mode != 0);
        let pc_stealth_run = feats.contains(&0xc5);
        let pc_stealth_ranks = pc.stats.rules.skill_ranks.get(2).copied().unwrap_or(0) as i32;
        let pc_stealth_skill = (pc_stealth_ranks + pc_dex_mod).max(0);

        let pc_equipped_shield = find_equipped_shield(pc);
        let pc_tag = String::from_utf8_lossy(&pc.object.tag).trim().to_string();
        let exile_sim_id = server
            .party
            .npcs
            .iter()
            .position(|&npc| npc == -1)
            .and_then(|idx| server.party.creatures.get(idx).copied())
            .or_else(|| server.party.creatures.first().copied())
            .filter(|&id| {
                area.creature(ObjectId(id))
                    .is_some_and(|c| c.data.object.current_hit_points() > 0)
            });

        let mut abilities = pc.stats.abilities;
        let bal_cha = tsl_sim::undivided::proximity_balance_tier(server, pc_id).charisma_bonus();
        let pc_balance_cha_preapplied = bal_cha > 0;
        if bal_cha > 0 {
            abilities[5] = abilities[5].saturating_add(bal_cha);
        }
        let is_exile_pc = !pc_is_droid
            && (exile_sim_id == Some(pc_id) || tsl_sim::undivided::exile_id(server) == Some(pc_id));
        let pc_undivided_tier = if is_exile_pc {
            tsl_sim::undivided::undivided_tier(server, pc_id)
        } else {
            0
        };
        let pc_undivided_prestige = if is_exile_pc {
            tsl_sim::undivided_prestige::active_undivided_prestige(server)
                .map_or(0, |a| a.as_global())
        } else {
            0
        };

        let pc_armor_item_mask = if pc_is_droid {
            0
        } else {
            pc.equipment
                .iter()
                .rev()
                .find(|(slot, _)| *slot == 0x02)
                .map_or(0, |(_, it)| {
                    let live_item_type = tsl_world::rules::int_value(
                        &server.rules,
                        tsl_world::rules::Table::BaseItems,
                        it.base_item as i32,
                        "itemtype",
                    )
                    .and_then(|v| u8::try_from(v).ok());
                    crate::force_wheel::armor_item_mask_from_base_item(it.base_item, live_item_type)
                })
        };
        let has_saved_combo_globals = crate::gui_combo_builder::COMBO_EXT_KEYS
            .iter()
            .flat_map(|row| row.iter())
            .any(|k| tsl_nwscript::commands::globals::find(&server.globals, k.as_bytes()).is_some());
        let custom_combo_loadout = if has_saved_combo_globals {
            static COMBO_CAT: std::sync::OnceLock<crate::combo_hitbox_preview::MoveCatalog> =
                std::sync::OnceLock::new();
            let cat = COMBO_CAT.get_or_init(|| {
                crate::combo_hitbox_preview::MoveCatalog::from_catalog_and_toml(None, None)
            });
            crate::gui_combo_builder::load_combo_loadout_from_globals(&server.globals, cat)
        } else {
            None
        };

        Some(SimPartySnapshot {
            pc_id,
            pc_tag,
            pc_name,
            exile_sim_id,
            pc_is_droid,
            pc_min_one_hp: pc.object.min_one_hp != 0,
            pc_in_sim_combat,
            pc_movement_rate,
            pc_medical_items,
            pc_mine_items,
            pc_grenade_items,
            pc_wrist_launcher_equipped,
            pc_rocket_items,
            pc_equipped_shield,
            pc_stealth_active,
            pc_stealth_run,
            pc_stealth_skill,
            pc_mandalore_implant,
            tactical_int_combat,
            solo_ring_bout: unarmed_ring_bout || solo_story_duel || polar_vision_active,
            unarmed_ring_bout,
            telos_relay_bout,
            polar_vision_active,
            pc_ac,
            closed_door_boxes,
            solid_placeable_obstacles,
            abilities,
            level,
            classes,
            feats,
            known_powers,
            good_evil: pc.stats.good_evil.min(100) as u8,
            pc_undivided_tier,
            pc_undivided_prestige,
            pc_balance_cha_preapplied,
            max_hp,
            current_hp,
            max_fp,
            current_fp,
            vanilla_difficulty: server.rules.difficulty.min(2),
            pc_armor_item_mask,
            custom_combo_loadout,
            main_weapon,
            off_weapon,
            companions,
            hostiles,
        })
    }
}

/// Classifies an overlay's gamepad input class into `(in_dialog, ui_capturing)`.
#[inline]
pub fn classify_overlay_input(class: crate::gamepad::Class) -> (bool, bool) {
    use crate::gamepad::Class;
    let in_dialog = matches!(class, Class::Dialog);
    let ui_capturing = matches!(class, Class::Gui | Class::Dialog | Class::MiniGame);
    (in_dialog, ui_capturing)
}

/// Player lightsaber-deflect & dodge-evade snapshot forwarded each frame to Telos combat hooks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RedeemedPlayerCombatFlags {
    pub is_deflecting: bool,
    pub is_evading: bool,
    pub is_perfect_parry: bool,
    pub speeder_drive: crate::player_speeder::SpeederDriveInput,
    pub speeder_combat: crate::player_speeder::SpeederCombatInput,
}

/// Live Telos Surface / Speeder / Swoop Finisher HUD context bridged from `PlayUi` -> `RedeemedPlaytest`.
#[derive(Clone, Debug, Default)]
pub struct TelosLiveHudContext {
    pub swoop_finisher_prompt: Option<crate::swoop_driveby::SwoopFinisherPrompt>,
    pub swoop_ram_telegraph: Option<crate::swoop_driveby::SwoopRamTelegraph>,
    pub speeder_hud: Option<crate::player_speeder::SpeederHudSnapshot>,
    pub speeder_mounted: bool,
    pub speeder_interact_prompt: Option<crate::player_speeder::SpeederInteractPrompt>,
    pub speeder_rider_pose: Option<crate::player_speeder::MountedRiderPose>,
}

/// Real-time Redeemed hit event forwarded to `SwoopDrivebyState::on_creature_damaged` and
/// `TelosTankBossState::on_damaged` so mounted mercs & `DrdTank` react authoritatively.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RedeemedSimHitEvent {
    pub sim_id: u32,
    pub raw_damage: i32,
    pub kind: crate::telos_tank_boss::TankDamageKind,
    pub from_pos: Vec3,
    pub new_hp: i32,
    pub max_hp: i32,
    pub forward_dodge_light: bool,
}

/// Real-time Force Push / Whirlwind / Force Wave cast event forwarded to `SwoopDrivebyState::on_force_push`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RedeemedForcePushEvent {
    pub origin: Vec3,
    pub forward: Vec3,
    pub radius: f32,
    pub cone_cos: f32,
    pub force_strength: f32,
}

/// Real-time Force Stun / Stasis / Insanity / Knockdown event forwarded to `SwoopDrivebyState::on_creature_stunned`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RedeemedCreatureStunEvent {
    pub sim_id: u32,
    pub duration_s: f32,
}

/// Runtime combat mode when a Redeemed Combat pack is mounted (`Classic` = dormant 100% vanilla
/// KOTOR II round-based combat; `Action` = live Redeemed real-time combat).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LiveCombatMode {
    #[default]
    Classic,
    Action,
}

impl LiveCombatMode {
    #[inline]
    pub const fn is_action(self) -> bool {
        matches!(self, Self::Action)
    }

    #[inline]
    pub const fn is_classic(self) -> bool {
        matches!(self, Self::Classic)
    }

    #[inline]
    pub const fn from_bool(enabled: bool) -> Self {
        if enabled { Self::Action } else { Self::Classic }
    }
}

/// Minimum debounce interval between live `F7` Action <-> Classic combat mode toggles.
const LIVE_COMBAT_TOGGLE_DEBOUNCE_S: f32 = 0.35;

/// Optional opt-in combat playtest & controls menu hook installed on [`Viewer`] only when
/// `--redeemed-pack` is active (`None` = 100% vanilla behavior).
pub trait PlaytestHook {
    /// Whether live Redeemed Action combat is currently active (`false` = dormant Classic mode).
    fn is_live_enabled(&self) -> bool {
        true
    }

    /// Atomically switches between Redeemed Action (`enabled = true`) and Classic KOTOR II
    /// (`enabled = false`) combat mid-session without restarting. When `announce` is `true`,
    /// queues a brief non-blocking mode toast via the top bark bubble.
    fn set_live_enabled(&mut self, _enabled: bool, _announce: bool, _scene: &mut Scene, _play: Option<&mut Play>) {}

    /// Tells the hook whether a KOTOR II conversation or modal GUI screen is currently capturing input.
    fn set_overlay_state(&mut self, _in_dialog: bool, _ui_capturing: bool) {}

    /// Synchronizes the Options -> Mods "Floating Damage Numbers" toggle (`true` = show, `false` = hide)
    /// so disabling floating damage numbers gates BOTH Classic and Redeemed combat readouts.
    fn set_floating_damage_numbers_enabled(&mut self, _enabled: bool) {}

    /// Syncs the latest authoritative PC, party, weapon, and area hostile snapshot from `tsl-sim`.
    fn sync_sim_snapshot(&mut self, _snap: &SimPartySnapshot) {}

    /// Number of active beneficial buffs currently running in Redeemed Combat (e.g. Force Speed,
    /// Knight Speed, Valor, Energy/Force Resistance, Stims) so the vanilla KOTOR II party portrait
    /// renders its classic blue up-arrow effect indicator (`lbl_micomeff02` / `LBL_CMBTEFCTINC1`).
    fn active_good_buff_count(&self) -> u8 {
        0
    }

    /// Per-character active beneficial buff counts `(sim_id, count)` across the active PC and
    /// Force-Chain-bonded / background party members (e.g. Exile <-> Kreia) so bottom-right party
    /// portraits display blue up-arrow icons on BOTH Exile and Kreia without leaking onto Atton.
    fn active_good_buff_counts_by_sim_id(&self) -> Vec<(u32, u8)> {
        Vec::new()
    }

    /// Optional writeback of Redeemed combat `(pc_sim_id, current_hp, current_fp)` back into `tsl-sim`.
    fn take_sim_vitals_sync(&mut self) -> Option<(u32, i16, i16)> {
        None
    }

    /// Drains live non-lethal enemy `(sim_id, current_hp)` updates back into `tsl-sim` so
    /// toggling `F7` mid-fight preserves exact damage in Classic Combat mode.
    fn take_sim_enemy_hp_sync(&mut self) -> Vec<(u32, i16)> {
        Vec::new()
    }

    /// Handles mouse-wheel scrolling over the Redeemed bottom-left action bar; returns `true` if consumed.
    fn on_mouse_wheel(&mut self, _up: bool, _scene: &mut Scene, _play: Option<&mut Play>) -> bool {
        false
    }

    /// Returns `true` when gamepad `RT` is allowed to trigger KOTOR II mid-combat party cycling
    /// even if `on_pad` consumed the frame for active Redeemed combat controls.
    fn allow_pad_party_switch(&self) -> bool {
        true
    }

    /// Invoked immediately after a mid-combat party leader switch (`RT` / `Tab`) so Redeemed combat
    /// drops any stale attack windup, sniper charge, guard hold, or target lock from the previous PC.
    fn on_party_switched(&mut self) {}

    /// Updates cached window pixel size after OS resize so action-bar hit-testing stays exact.
    fn on_resized(&mut self, _size: (u32, u32)) {}

    /// Clears transient held/hovered input states on OS focus loss.
    fn on_focus_lost(&mut self) {}

    /// Clears hover state when the mouse cursor leaves the window.
    fn on_cursor_left(&mut self) {}

    /// Returns `true` once when the playtest hook requested a door / transition-trigger interaction
    /// (e.g., Gamepad `A` or Keyboard `F`), so `Viewer` dispatches through the authoritative server
    /// (`PlayUi::use_door_ahead`) instead of client-only `Play::use_door`.
    fn take_interact_door_request(&mut self) -> bool {
        false
    }

    /// Drains a one-shot vanilla target cycle request (`-1` = Prev / `Q`, `+1` = Next / `E`),
    /// used when a quick controller `RB` tap in campaign exploration should cycle to the next
    /// target while `RB + Button` remains reserved for Force/Tech powers.
    fn take_cycle_target_request(&mut self) -> Option<i8> {
        None
    }

    /// Handles a controller D-Pad event (`0x2f..=0x32`) when no vanilla HUD target menu slot
    /// claimed it (allowing D-Pad to navigate Redeemed's 8-slot bar in open exploration while
    /// giving targeted lockers/doors/mines first priority for `[Bash | Security | Disable Mine]`).
    fn on_fallback_dpad(&mut self, _event: u32, _scene: &mut Scene, _play: Option<&mut Play>) -> bool {
        false
    }

    /// Updates the current diegetic interaction prompt `(verb, display_name)` from the live area
    /// (e.g. `Some(("USE", "Computer Console"))`) so Redeemed HUD renders `[E / A]` prompts cleanly
    /// while the vanilla HUD is hidden.
    fn set_interact_prompt(&mut self, _prompt: Option<(String, String)>) {}

    /// Whether Redeemed Combat Mode is currently active and wants to replace the vanilla KOTOR II
    /// RPG HUD + target reticle (`false` = pure original KOTOR II exploration with vanilla HUD,
    /// vanilla blue/red target reticle, minimap, party portraits, and `[Open | Security | Bash]` bar;
    /// `true` = active combat with Redeemed action-combat HUD & controls).
    fn wants_combat_hud(&self) -> bool {
        true
    }

    /// Whether the vanilla bottom-left 6-slot action bar should be replaced by Redeemed's 8-slot bar.
    fn wants_hide_vanilla_action_bar(&self) -> bool {
        false
    }

    /// Whether the hook actively intercepts non-bar combat mouse buttons (LMB light, RMB tap heavy,
    /// MMB target lock) even while the vanilla HUD remains visible (`wants_combat_hud() == false`).
    fn wants_action_mouse(&self) -> bool {
        self.wants_combat_hud()
    }

    /// Whether LMB clicks on the bottom-left action bar should be tested and claimed BEFORE
    /// `Overlay::mouse_button` runs so clicking spells/arrows never triggers a world click or swing.
    fn handles_action_bar_click(&self) -> bool {
        false
    }

    /// Tests and handles a mouse button against the bottom-left action bar; returns `true` if
    /// the click landed on the action bar and was consumed.
    fn on_action_bar_mouse_button(
        &mut self,
        _button: MouseButton,
        _pressed: bool,
        _looking: bool,
        _scene: &mut Scene,
        _play: Option<&mut Play>,
    ) -> bool {
        false
    }

    /// Drains a pending ambient bark `(text, duration_s)` to display in KOTOR II's authentic top-menu barkbubble.
    fn take_bark_request(&mut self) -> Option<(String, f32)> {
        None
    }

    /// Drains a pending inventory medical/antidote/stimulant/repair item activation `(resref_lowercase)`.
    fn take_medpac_use_request(&mut self) -> Option<String> {
        None
    }

    /// Drains a pending inventory mine/trap kit activation `(resref_lowercase)`.
    fn take_mine_use_request(&mut self) -> Option<String> {
        None
    }

    /// Drains a pending inventory grenade throw consumption `(resref_lowercase)`.
    fn take_grenade_use_request(&mut self) -> Option<String> {
        None
    }

    /// Drains a pending Mandalore implant switch request (`1..=4`).
    fn take_mandalore_implant_request(&mut self) -> Option<i8> {
        None
    }

    /// Drains pending equipped-shield charge consumption requests (equipment slot bitmasks, e.g. `0x80`/`0x100`).
    fn take_shield_charge_consume_requests(&mut self) -> Vec<u32> {
        Vec::new()
    }

    /// Returns `true` once when a failed attack-from-stealth check should break PC stealth in `tsl-sim`.
    fn take_break_stealth_request(&mut self) -> bool {
        false
    }

    /// Whether the modal controls/keybind menu is currently open (pauses driving & look).
    fn menu_open(&self) -> bool {
        false
    }

    /// Opens the KOTOR II // Redemption settings & controls overlay (invoked from In-Game
    /// Settings -> Redemption, working in BOTH Redeemed Action and Classic modes).
    fn open_controls_menu(&mut self, _scene: &mut Scene, _play: Option<&mut Play>) {}

    /// Whether the hook currently captures movement & camera sticks (modal overlay OR radial wheel).
    fn captures_sticks(&self) -> bool {
        self.menu_open()
    }

    /// True while a Redeemed modal overlay or radial wheel is capturing UI/controller focus.
    fn wants_ui_capture(&self) -> bool {
        self.menu_open() || self.captures_sticks()
    }

    /// Gameplay dt multiplier (`1.0` normally; `0.22` during bullet-time Radial Style Wheel).
    fn time_scale(&self) -> f32 {
        1.0
    }

    /// Prewarms the playtest HUD/menu GPU pipelines and icon/controller textures before frame 0.
    fn prewarm_renderer(&mut self, _device: &wgpu::Device, _queue: &wgpu::Queue, _format: wgpu::TextureFormat) {}

    /// Processes the live controller frame; returning `true` consumes button events so vanilla
    /// `gamepad::menu_events` does not clash with Redeemed action-combat bindings.
    fn on_pad(
        &mut self,
        _pad_name: &str,
        _pad_ids: Option<(u16, u16)>,
        _frame: Option<&crate::gamepad::PadFrame>,
        _scene: &mut Scene,
        _play: Option<&mut Play>,
    ) -> bool {
        false
    }

    /// Synchronizes the hook's previous-frame button edge latch without firing button actions
    /// (used when the window consumes START/BACK to clear a pause banner).
    fn sync_pad_frame_silent(
        &mut self,
        _pad_name: &str,
        _pad_ids: Option<(u16, u16)>,
        _frame: &crate::gamepad::PadFrame,
    ) {
    }

    /// Processes a keyboard key event; returning `true` consumes it.
    #[allow(clippy::too_many_arguments)]
    fn on_key(
        &mut self,
        _code: KeyCode,
        _pressed: bool,
        _repeat: bool,
        _shift: bool,
        _alt: bool,
        _scene: &mut Scene,
        _play: Option<&mut Play>,
    ) -> bool {
        false
    }

    /// Cursor movement in physical window pixels.
    fn on_mouse_move(&mut self, _x: f32, _y: f32, _window: (u32, u32)) {}

    /// Mouse button press/release; returning `true` consumes it.
    fn on_mouse_button(
        &mut self,
        _button: MouseButton,
        _pressed: bool,
        _looking: bool,
        _scene: &mut Scene,
        _play: Option<&mut Play>,
    ) -> bool {
        false
    }

    /// Runs right before `Play::frame`: may advance the Redeemed controller, apply root motion
    /// and pose override, and return the locomotion input passed to `Play::frame`.
    #[allow(clippy::too_many_arguments)]
    fn pre_play_frame(
        &mut self,
        _dt: f32,
        _paused: bool,
        input: Vec2,
        _walking: bool,
        _scene: &mut Scene,
        _play: &mut Play,
    ) -> Vec2 {
        input
    }

    /// Runs right after `Play::frame`: handles hitstop trail freeze, impact sparks/audio,
    /// controller rumble, and optional subtle title telemetry suffix.
    fn post_play_frame(
        &mut self,
        _dt: f32,
        _paused: bool,
        _raw_input: Vec2,
        _scene: &mut Scene,
        _play: &mut Play,
        _pad: Option<&mut (dyn crate::gamepad::Pad + 'static)>,
    ) -> Option<String> {
        None
    }

    /// Called after a module transition replaces `scene` and `play`.
    fn on_module_loaded(&mut self, _scene: &mut Scene, _play: &mut Play) {}

    /// Drains simulation object IDs of real module hostiles (e.g., Kinrath in `604dan`) slain by
    /// Redeemed real-time combat so `PlayUi` can execute authentic KOTOR II `EffectDeath` + corpse looting.
    fn take_sim_kills(&mut self) -> Vec<u32> {
        Vec::new()
    }

    /// Drains simulation object IDs of low-HP surrendering superbosses (e.g. Peragus Hangar
    /// `pr_106_boss`) so `PlayUi` can launch their authentic KOTOR II surrender dialogue cutscene.
    fn take_sim_surrenders(&mut self) -> Vec<u32> {
        Vec::new()
    }

    /// Returns `true` once when the Exile was knocked out inside the Telos Polar Plateau (`261tel`)
    /// "White Silence" vision (`PR_DISTURB_261TEL == 2`), waking them safely on the snow ridge with
    /// stashed weapons restored instead of triggering Game Over.
    fn take_polar_vision_ko_request(&mut self) -> bool {
        false
    }

    /// Drains a one-shot non-lethal KO abort request for Galactic Unarmed Fighting Circuit cage
    /// bouts so Exile drops to 1 HP, the bout ends cleanly (`THE VICTOR IS [OPPONENT]`), stowed
    /// weapons restore, and Game Over never triggers.
    fn take_unarmed_ring_ko_request(&mut self) -> bool {
        false
    }

    /// Party companions currently driven by the real-time combat controller (`(sim_id, pos, facing_rad)`).
    /// Empty out of combat so `PlaySim` resumes native follow formation cleanly.
    fn active_combat_companions(&self) -> Vec<(u32, Vec3, f32)> {
        Vec::new()
    }

    /// `true` while live real-time combat is active so the area's KOTOR II battle music plays.
    fn in_active_combat(&self) -> bool {
        false
    }

    /// Live player lightsaber-deflect / dodge-evade flags for crossfire & boss attack resolution.
    fn player_combat_flags(&self) -> RedeemedPlayerCombatFlags {
        RedeemedPlayerCombatFlags::default()
    }

    /// Tells `RedeemedPlaytest` which live `sim_id`s are currently piloted externally by Telos
    /// subsystems (mounted swoop riders, `232tel` `DrdTank` boss) so it preserves targetability
    /// and hit/Force-Push forwarding without overwriting their 3D transforms.
    fn set_telos_externally_piloted(&mut self, _ids: &[u32]) {}

    /// Drains live enemy hit events for `SwoopDrivebyState::on_creature_damaged` & `TelosTankBossState::on_damaged`.
    fn take_telos_sim_hits(&mut self) -> Vec<RedeemedSimHitEvent> {
        Vec::new()
    }

    /// Drains live Force Push / Whirlwind / Force Wave casts for `SwoopDrivebyState::on_force_push`.
    fn take_telos_force_pushes(&mut self) -> Vec<RedeemedForcePushEvent> {
        Vec::new()
    }

    /// Returns a sanitized copy of `frame` with any release-suppressed Force Wheel chord buttons
    /// (`X/A/B/LT/RT/Y`, `D-Pad`, `R3`) masked out so early `RB` release never leaks into dodge,
    /// parry, or party switching.
    fn mask_pad_frame(&self, frame: &crate::gamepad::PadFrame) -> crate::gamepad::PadFrame {
        *frame
    }

    /// Loads or saves `ForceWheelState` (`PR_FW_LOADOUT` `KIND_STRING`) against `GLOBALVARS.res`.
    fn sync_force_wheel_globals(&mut self, _globals: &mut tsl_nwscript::commands::globals::Image, _load: bool) {}

    /// Returns `true` once when `ForceWheelState` bindings changed and should flush to `GLOBALVARS.res`.
    fn take_force_wheel_globals_dirty(&mut self) -> bool {
        false
    }

    /// Feeds live Telos Surface swoop finisher / ram telegraph / utility speeder HUD context.
    fn set_telos_live_context(&mut self, _ctx: TelosLiveHudContext) {}

    /// Drains a pending `[Y] FINISHER!` request against a prone thrown swoop mercenary.
    fn take_telos_finisher_request(&mut self) -> bool {
        false
    }

    /// Drains a pending interact request aimed at Camp #1 broken speeder / enemy wreck / utility speeder.
    fn take_telos_speeder_interact_request(&mut self) -> bool {
        false
    }

    /// Applies feedback/hitstop/slow-mo from an executed `[Y] FINISHER!` against a prone swoop rider.
    fn on_telos_finisher_executed(&mut self, _exec: &crate::swoop_driveby::SwoopFinisherExecution, _play: Option<&mut Play>) {}

    /// Executes mounted utility speeder Force/Grenade saddle actions without dismounting.
    fn on_telos_speeder_combat_actions(
        &mut self,
        _actions: &[crate::player_speeder::SpeederCombatAction],
        _scene: &mut Scene,
        _play: Option<&mut Play>,
    ) {
    }

    /// Drains live Force Stun / Knockdown events for `SwoopDrivebyState::on_creature_stunned`.
    fn take_telos_creature_stuns(&mut self) -> Vec<RedeemedCreatureStunEvent> {
        Vec::new()
    }

    /// Draws the opt-in Redeemed combat HUD, bullet-time Radial Style Wheel, and/or 4-tab overlay.
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        _target: &wgpu::TextureView,
        _format: wgpu::TextureFormat,
        _size: (u32, u32),
        _gamma: f32,
        _camera: &Camera,
    ) {
    }
}

/// How near a door the player must be to open or close it with E.
const DOOR_REACH: f32 = 3.0;

/// E's door: the nearest door of `area` within reach in front of a player at `at` facing `facing` (radians), its
/// open state and tag.
pub fn door_ahead(area: &crate::area::SimArea, at: Vec3, facing: f32) -> Option<(tsl_world::ObjectId, u8, String)> {
    let ahead = Vec3::new(facing.cos(), facing.sin(), 0.0);
    area.objects
        .values()
        .filter_map(|t| match t {
            tsl_sim::Thing::Door(d) => Some((d.object.id, Vec3::from(d.object.position()), d.current_open_state, String::from_utf8_lossy(&d.object.tag).into_owned())),
            _ => None,
        })
        .filter(|(_, p, _, _)| {
            let to = *p - at;
            to.length() <= DOOR_REACH && to.truncate().dot(ahead.truncate()) > 0.0
        })
        .min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at)))
        .map(|(id, _, state, tag)| (id, state, tag))
}

/// F4's save: the game as --play has it, written somewhere; the line to print.
pub type SaveGame = Box<dyn Fn(&Play, Option<&tsl_sim::server::Server>) -> Result<String, String>>;

impl Play {
    /// The log line for a route that a closed door ended: the nearest closed door round the player and its lock.
    fn route_blocked_by_door(ground: Ground<'_>, at: Vec3) -> String {
        let door = match ground {
            Ground::Sim(sim) => sim
                .things()
                .filter_map(|t| match t {
                    tsl_sim::Thing::Door(d) if d.current_open_state == tsl_sim::door::CLOSED => Some((Vec3::from(d.object.position()).distance(at), format!("{} (the walking world's {:#x}, {})", String::from_utf8_lossy(&d.object.tag), d.object.id.0, if d.locked != 0 { "locked" } else { "unlocked" }))),
                    _ => None,
                })
                .filter(|(distance, _)| *distance < 3.0)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, name)| name),
            Ground::Walls(_) | Ground::None => None,
        };
        format!(
            "ui: the walk ends at {:.2},{:.2},{:.2}: a closed door is in the way ({}); the game opens no door on a route, the route is dropped; click the door or press E",
            at.x,
            at.y,
            at.z,
            door.as_deref().unwrap_or("no closed door within 3 m: another object")
        )
    }

    /// One frame of --play: the keys' `input` (x right, y forward, camera-relative; `walking`
    /// halves it) drives the player, or G's route walks it; the creatures the simulation moves
    /// follow; the follow camera takes `follow_input` and follows; with `advance` the scene's
    /// time moves on by `dt`. A transition that goes. `server`: the server's current area, which
    /// `World::Server` walks on (`--client messages`; the overlay holding the simulation hands it in).
    pub fn frame(&mut self, scene: &mut Scene, input: Vec2, walking: bool, dt: f32, advance: bool, server: Option<&crate::area::SimArea>) -> Option<tsl_sim::transition::Destination> {
        let ground = self.world.ground(server);
        if self.world.is_server() && matches!(ground, Ground::None) && (input != Vec2::ZERO || self.route.is_some()) {
            println!("ui: the walk does nothing: the walking world is the server's area and no server area was handed in this frame");
        }
        if let Some(creature) = self.route_detour.take() {
            // Nobody ran the server walk's way round (no simulation here): the walk ends at the creature.
            let at = self.player.pos;
            println!("ui: G's walk ends blocked at {:.2},{:.2},{:.2}: creature {creature:#x} of the walking world is in the way and no simulation is here to plot the way round it", at.x, at.y, at.z);
            self.route = None;
        }
        let from = self.player.pos;
        // G's walk that has reached its last point is over: the server's moves of the player show again
        // (a route left empty kept dropping them, so a click's action after a `goto=` never moved it).
        if self.route.as_ref().is_some_and(|r| r.points.is_empty()) {
            self.route = None;
        }
        // : the client's movement input (the keys, or G's route) is moving the player.
        // While paused (`!advance`), freeze movement, facing, creatures, and camera shake so the
        // body cannot slide away from attached heads/weapons whose bone poses don't update (R2-18).
        if advance {
            let input = if self.debilitated { Vec2::ZERO } else { input };
            if self.debilitated {
                self.route = None;
            }
            scene.input_moving = input != Vec2::ZERO || self.route.is_some();
            // The module camera's orientation as the stick camera set it last frame
            // (Control_SetCameraOrientation: YawPitchRoll(the look yaw, the look pitch, 0)).
            let camera = crate::head_turn::yaw_pitch_roll(self.follow.look_yaw, self.follow.look_pitch, 0.0);
            let motion = &mut self.motion;
            // The server moved the player's creature (motion.rs `server_move`):
            // - A server teleport (> 1.5 m jump, e.g. Dueling Ring exit/entry or Polar Vision warp)
            //   MUST ALWAYS win over held stick/WASD input and active click routes, clearing `route`
            //   so `sync_player` on the next frame never snaps Exile back inside the previous room!
            // - Normal short server walks still defer to player keys / active G routes as before.
            let pending_server = motion.server_move.take();
            let server_teleport = pending_server.is_some_and(|(pos, _, _)| {
                (pos - self.player.pos).truncate().length() > 1.5
                    || (pos.z - self.player.pos.z).abs() > 1.5
            });
            if server_teleport {
                self.route = None;
                self.route_detour = None;
            }
            let server = if server_teleport || (input == Vec2::ZERO && self.route.is_none()) {
                pending_server
            } else {
                None
            };
            // The keys' drive: its forward speed for (Scene::drive_pick).
            let mut driven = None;
            let (animation, shown) = if let Some((pos, facing, running)) = server {
                motion.drive.reset();
                motion.control.reset_drive_acceleration();
                self.player.pos = pos;
                self.player.facing = facing;
                let mult = if self.speed_multiplier.is_finite() && self.speed_multiplier > 0.0 { self.speed_multiplier.clamp(0.1, 4.0) } else { 1.0 };
                let (w, r) = (self.player.walk_speed * mult, self.player.run_speed * mult);
                match self.instance {
                    // The animation is the server's as its updates synced it (PlaySim::player_animation
                    // ClientServerSyncHandler_Animation ): with one, nothing is guessed from the
                    // distance moved (a jump moves the creature with no animation of its own).
                    Some(instance) => (None, scene.drive_creature(instance, &motion.gait, pos, facing, scene.client_last_server(instance), Some(running), (w, r), dt)),
                    None => {
                        let animation = motion.player.observe(&motion.gait, pos, facing, Some(running), (w, r), dt);
                        (Some(animation), motion.player.angle())
                    }
                }
            } else if input != Vec2::ZERO || self.route.is_none() {
                // The keys drive the player: CSWPlayerControlCamRelative::Control (control.rs) on
                // ProcessInput's axes, the step through the walkmesh (player.rs `Driven`).
                if input != Vec2::ZERO {
                    self.route = None;
                }
                let (up_down, left_right) = crate::player::drive_axes(input.y, input.x);
                motion.control.set_up_down(up_down);
                motion.control.set_left_right(left_right);
                motion.control.set_player_walking(walking as u32);
                let walk = ground.walking(&self.walker);
                let mut numbers = crate::player::drive_numbers_for(&motion.gait, self.stealth, self.stealth_run);
                if self.speed_multiplier != 1.0
                    && self.speed_multiplier.is_finite()
                    && let Some(c) = numbers.creature.as_mut()
                {
                    let mult = self.speed_multiplier.clamp(0.1, 4.0);
                    c.max_speed *= mult;
                    c.walk_speed *= mult;
                    c.accel *= mult;
                }
                let mut host = crate::player::Driven {
                    player: &mut self.player,
                    walk: &walk,
                    orientation: &mut motion.orientation,
                    camera,
                    numbers,
                    speed: &mut motion.drive.speed,
                    rate: 0.0,
                    turn: 0.0,
                    moved: Moved::Idle,
                };
                motion.control.control(&mut host, dt);
                motion.drive.velocity = Vec2::new(motion.control.state[0], motion.control.state[1]);
                motion.player = Mover { last: Some(self.player.pos), facing: Vec2::from_angle(self.player.facing) };
                if let Some(instance) = self.instance {
                    scene.set_mover(instance, motion.player);
                }
                driven = Some((motion.drive.speed, motion.gait));
                (Some(motion.drive.animation(&motion.gait)), self.player.facing)
            } else {
                // G's walk, as the server moves a creature along its path: the client shows it as
                // it shows any creature the server moves (the walk's rate, the turn in place).
                motion.drive.reset();
                motion.control.reset_drive_acceleration();
                let mult = if self.speed_multiplier.is_finite() && self.speed_multiplier > 0.0 { self.speed_multiplier.clamp(0.1, 4.0) } else { 1.0 };
                let route_run = !walking && !(self.stealth && !self.stealth_run);
                let moved = self.route.as_mut().map(|route| self.player.follow_scaled(&ground.walking(&self.walker), route, route_run, dt, mult));
                let detour = self.player.met.filter(|_| moved == Some(Moved::Blocked) && self.route.as_ref().is_some_and(|r| r.request.is_some()));
                if let Some(creature) = detour {
                    let at = self.player.pos;
                    println!("ui: G's walk meets creature {creature:#x} of the walking world at {:.2},{:.2},{:.2}: the server walk's way round it is asked", at.x, at.y, at.z);
                    self.route_detour = Some(creature);
                } else if moved == Some(crate::player::Moved::Blocked) {
                    let at = self.player.pos;
                    if self.player.refused == Some(tsl_walkmesh::DirectLine::Object) {
                        println!("{}", Play::route_blocked_by_door(ground, at));
                    }
                    let why = match self.player.refused {
                        Some(tsl_walkmesh::DirectLine::Object) => "a door or placeable is in the way",
                        Some(tsl_walkmesh::DirectLine::Creature) => "a creature is in the way",
                        Some(_) => "the step test refused the step",
                        None => "no height for the step on the walkmesh, or the query declined",
                    };
                    println!("ui: G's walk ends blocked at {:.2},{:.2},{:.2}: {why}", at.x, at.y, at.z);
                    self.route = None;
                }
                let mult = if self.speed_multiplier.is_finite() && self.speed_multiplier > 0.0 { self.speed_multiplier.clamp(0.1, 4.0) } else { 1.0 };
                let (w, r) = (self.player.walk_speed * mult, self.player.run_speed * mult);
                let route_run = !walking && !(self.stealth && !self.stealth_run);
                match self.instance {
                    Some(instance) => (None, scene.drive_creature(instance, &motion.gait, self.player.pos, self.player.facing, None, Some(route_run), (w, r), dt)),
                    None => {
                        let animation = motion.player.observe(&motion.gait, self.player.pos, self.player.facing, Some(route_run), (w, r), dt);
                        (Some(animation), motion.player.angle())
                    }
                }
            };
            if let Some(instance) = self.instance {
                // Models face +Y.
                scene.set_transform(instance, self.player.pos + self.shake_offset, shown - std::f32::consts::FRAC_PI_2);
                if !self.pose_override
                    && let Some(animation) = animation
                {
                    let picked = driven.is_some_and(|(speed, gait)| scene.drive_pick(instance, speed, &gait, dt));
                    if !picked {
                        scene.set_motion(instance, &animation);
                    }
                }
            }
            // When the simulation server drives creatures (`server_travel`), `PlaySim::frame` already
            // drove every creature this frame; running `Play::move_creatures` again would compute
            // zero delta from `mover.last` and snap walking droids/NPCs back to pause every frame (R2-46).
            if !self.server_travel {
                Play::move_creatures(&mut self.motion, self.instance, scene, ground, dt);
            }
            // The module's camera shake: the offsets
            // the stick camera's look adds (src/follow.rs ModuleShake; the shake option taken as on).
            if let Some(offsets) = scene.vfx.shake.frame(dt, true, &mut || scene.rand.rand()) {
                self.follow.shake = offsets;
            }
        } else {
            scene.input_moving = false;
            self.motion.drive.velocity = Vec2::ZERO;
            self.motion.drive.speed = 0.0;
        }
        // The camera follows (CSWCameraOnAStick::Control, after the creatures moved).
        if self.modes.active() && advance {
            // The other camera instead (camera_view.rs); the free look turns the player only when running.
            self.player.facing = self.modes.turned_facing(self.player.facing, self.follow_input.turn, dt);
            if matches!(self.modes.other, Some(crate::camera_view::Other::FreeLook(_))) {
                self.motion.player.facing = Vec2::from_angle(self.player.facing);
                if let Some(instance) = self.instance {
                    scene.set_transform(instance, self.player.pos + self.shake_offset, self.player.facing - std::f32::consts::FRAC_PI_2);
                }
            }
        }
        let rays = ground.rays_in(scene, self.motion.appearance.as_deref());
        if self.modes.active() {
            // The death camera of a game over is on the last party member killed, which is not always the player (camera_view.rs `death_on`).
            let (instance, position, facing) = match self.modes.death_subject.filter(|_| matches!(self.modes.other, Some(crate::camera_view::Other::Death(_)))) {
                Some((instance, position, facing)) => (Some(instance), position, facing),
                None => (self.instance, self.player.pos, self.player.facing),
            };
            let node = |name: &str| crate::camera_view::model_node(scene, instance, name);
            let table = self.motion.camerastyle.clone();
            let subject = crate::camera_view::Subject { node: &node, position, facing, table: table.as_deref(), row: self.motion.style };
            // The rotate keys (A/D) set the creature's turn rate in the free look, not modelled.
            self.modes.frame(&subject, dt, self.follow_input.tilt, 0.0, &rays);
        } else {
            self.follow.frame(self.player.pos, Vec3::Z, &self.follow_input, dt, &rays);
        }
        self.follow_input.turn = 0.0;
        self.follow_input.tilt = 0.0;
        if advance {
            // The creatures' own animation choices (CSWCCreature::AIUpdate), then the poses.
            if self.pose_override
                && let Some(instance) = self.instance
            {
                let saved_client = scene.instances.get_mut(instance).and_then(|i| i.client.take());
                scene.client_frame(dt);
                if let Some(inst) = scene.instances.get_mut(instance) {
                    inst.client = saved_client;
                    inst.animations.clear();
                    inst.overlay = None;
                    inst.then = None;
                    inst.weight = 1.0;
                }
            } else {
                scene.client_frame(dt);
            }
            let t = scene.time + dt;
            let camera = self
                .view_override
                .clone()
                .or_else(|| self.modes.camera(crate::camera::DEFAULT_FOV))
                .unwrap_or_else(|| self.follow.camera(crate::camera::DEFAULT_FOV));
            scene.set_view(camera.position, camera.orientation());
            scene.update(t);
            self.commit_doors(t);
        }
        // Subareas entered and left, and a transition that goes (the server's, when an
        // overlay runs one: Overlay::transition).
        if self.server_travel {
            return None;
        }
        self.travel(from, scene.time)
    }

    /// The creatures the simulation has moved walk or run where it puts them, turning the
    /// way they go (motion.rs, as the client shows a creature the server moves).
    fn move_creatures(motion: &mut PlayMotion, instance: Option<usize>, scene: &mut Scene, ground: Ground<'_>, dt: f32) {
        let Some(sim) = ground.sim() else { return };
        for i in 0..scene.instances.len() {
            if Some(i) == instance || scene.instances[i].attach.is_some() {
                continue;
            }
            let Some(id) = scene.instances[i].placed.object else { continue };
            let Some(c) = sim.creature(id) else { continue };
            let pos = Vec3::from(c.data.object.position());
            let [ox, oy, _] = c.data.object.orientation();
            let wanted = if ox == 0.0 && oy == 0.0 { 0.0 } else { oy.atan2(ox) };
            // Taken over once the simulation moves it from where it first stood (another world,
            // --scripts' simulation, may be moving the scene's creature meanwhile).
            if !motion.moved.contains(&i) {
                let first = *motion.sim_at.entry(i).or_insert(pos);
                if (pos - first).length() < 0.01 {
                    continue;
                }
                motion.moved.insert(i);
            }
            let gait = motion.gait_of(c.data.stats.appearance_type as usize);
            scene.drive_creature(i, &gait, pos, wanted, None, None, (1.7, 5.4), dt);
        }
    }

    /// E: the nearest door within reach in front of the player opens (away from the player) or,
    /// open, closes, playing its animation; its state takes effect at the animation's door
    /// event. The line to log (the door's tag and what it does), if one was used.
    /// The walking world's own copy is opened (`World::Sim`): with the server's area walked on (`World::Server`) the
    /// door is the server's, and the caller sends the open-door input instead (play_ui.rs, the default action's message).
    pub fn use_door(&mut self, scene: &mut Scene) -> Option<String> {
        let World::Sim(sim) = &mut self.world else { return None };
        let (door, state, tag) = door_ahead(sim, self.player.pos, self.player.facing)?;
        let set = if state == tsl_sim::door::CLOSED {
            sim.open_door(door, Some(self.player.pos.to_array()))
        } else {
            sim.close_door(door)
        };
        let set = set?;
        let (once, then): (&[&str], &[&str]) = match (state, set) {
            (_, tsl_sim::door::OPEN_FRONT) => (&["opening1"], &["opened1"]),
            (_, tsl_sim::door::OPEN_BACK) => (&["opening2", "opening1"], &["opened2", "opened1"]),
            (2, _) => (&["closing2", "closing1"], &["closed"]),
            _ => (&["closing1"], &["closed"]),
        };
        let instance = scene.instances.iter().position(|i| i.attach.is_none() && i.placed.object == Some(door));
        let timing = instance.and_then(|i| scene.play_once(i, once, then, &["door"]));
        let after = timing.map_or(0.0, |(length, event)| event.unwrap_or(length));
        self.doors.retain(|(d, _)| *d != door);
        self.doors.push((door, scene.time + after));
        Some(format!("door {tag} {} ({:.2} s to its door event)", if state == tsl_sim::door::CLOSED { "opening" } else { "closing" }, after))
    }

    /// The doors whose animations have reached their door events take their new states.
    fn commit_doors(&mut self, now: f32) {
        let World::Sim(sim) = &mut self.world else { return };
        self.doors.retain(|&(door, at)| {
            if now >= at {
                sim.commit_door(door);
                false
            } else {
                true
            }
        });
    }
}

impl Play {
    /// The follow camera as it stands, with `like`'s lens.
    pub fn camera(&self, like: &Camera) -> Camera {
        let camera = self.modes.camera(like.fov).unwrap_or_else(|| self.follow.camera(like.fov));
        Camera { near: like.near, far: like.far, ..camera }
    }

    /// Caps Lock: the free look on the player, or back to the follow camera (camera_view.rs).
    pub fn caps_lock(&mut self, scene: &Scene, server: Option<&crate::area::SimArea>) -> String {
        let from = self.follow.camera(crate::camera::DEFAULT_FOV);
        let rays = self.world.ground(server).rays_in(scene, self.motion.appearance.as_deref());
        let instance = self.instance;
        let node = |name: &str| crate::camera_view::model_node(scene, instance, name);
        let table = self.motion.camerastyle.clone();
        let subject = crate::camera_view::Subject { node: &node, position: self.player.pos, facing: self.player.facing, table: table.as_deref(), row: self.motion.style };
        self.modes.caps_lock(&subject, &from, &rays)
    }
}

/// Chooses the swapchain [`wgpu::PresentMode`] honoring both V-Sync and the FPS limit preset
/// (`0 = Unlimited`, `30`, `60`, `120`, `144`):
/// - Unlimited (`0`), high-refresh (`> 60`), or V-Sync OFF: prefer `Mailbox` (tear-free unlocked),
///   falling back to `Immediate`, then `AutoNoVsync`.
/// - `60` with V-Sync ON: `AutoVsync` (paired with the 60 fps pacer so 144/240Hz displays still
///   cap cleanly at 60).
/// - `30`: prefer `Mailbox` -> `Immediate` -> `AutoNoVsync` -> `AutoVsync` so the 30 fps pacer
///   hits an exact 33.33 ms cadence without VBlank quantization judder.
pub fn select_present_mode(supported: &[wgpu::PresentMode], vsync: bool, fps_limit: u32) -> wgpu::PresentMode {
    let prefer_unlocked = |modes: &[wgpu::PresentMode]| -> wgpu::PresentMode {
        if modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else if modes.contains(&wgpu::PresentMode::Immediate) {
            wgpu::PresentMode::Immediate
        } else {
            wgpu::PresentMode::AutoNoVsync
        }
    };
    if fps_limit == 0 || fps_limit > 60 || !vsync {
        prefer_unlocked(supported)
    } else if fps_limit == 30 {
        if supported.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else if supported.contains(&wgpu::PresentMode::Immediate) {
            wgpu::PresentMode::Immediate
        } else if supported.contains(&wgpu::PresentMode::AutoNoVsync) {
            wgpu::PresentMode::AutoNoVsync
        } else {
            wgpu::PresentMode::AutoVsync
        }
    } else {
        wgpu::PresentMode::AutoVsync
    }
}

/// Human-readable label for FPS limit log messages (`0` -> `"Unlimited"`).
pub fn fps_limit_log_label(fps_limit: u32) -> String {
    if fps_limit == 0 {
        "Unlimited".to_string()
    } else {
        format!("{fps_limit} fps")
    }
}

/// Hybrid OS-sleep + precision short spin-loop frame pacer.
///
/// - When `fps_limit == 0` (Unlimited): ZERO sleep and ZERO spin — pure uncapped rendering!
/// - When `fps_limit > 0` (`30` / `60` / `120` / `144`): paces to `1.0 / fps_limit`, resets
///   the deadline cleanly if a frame falls more than `2 * target` behind (e.g. loading hitch or
///   Alt-Tab), and auto-adapts its sleep margin if the OS timer granularity overshoots so 120/144
///   FPS never gets quantized down to 64 FPS on default 15.6 ms Windows timer ticks.
#[derive(Clone, Debug)]
pub struct FramePacer {
    fps_limit: u32,
    next_deadline: Option<Instant>,
    sleep_margin: std::time::Duration,
}

impl FramePacer {
    pub fn new(fps_limit: u32) -> Self {
        Self {
            fps_limit,
            next_deadline: None,
            sleep_margin: std::time::Duration::from_micros(1500),
        }
    }

    pub fn fps_limit(&self) -> u32 {
        self.fps_limit
    }

    pub fn set_limit(&mut self, fps_limit: u32) {
        if self.fps_limit != fps_limit {
            self.fps_limit = fps_limit;
            self.next_deadline = None;
        }
    }

    pub fn reset(&mut self) {
        self.next_deadline = None;
    }

    pub fn target_frame_duration(fps_limit: u32) -> Option<std::time::Duration> {
        if fps_limit == 0 {
            None
        } else {
            Some(std::time::Duration::from_secs_f64(1.0 / f64::from(fps_limit)))
        }
    }

    /// Computes `(wait_duration, next_deadline)` for pure unit testing without wall-clock sleeps.
    pub fn plan_step(
        &mut self,
        now: Instant,
    ) -> Option<std::time::Duration> {
        let target = Self::target_frame_duration(self.fps_limit)?;
        let Some(prev_deadline) = self.next_deadline else {
            self.next_deadline = Some(now + target);
            return None;
        };
        if now >= prev_deadline + target * 2 {
            // Fell far behind (loading screen, Alt-Tab, hitch): resync cleanly with no catch-up burst.
            self.next_deadline = Some(now + target);
            return None;
        }
        let wait = prev_deadline.checked_duration_since(now);
        self.next_deadline = Some(prev_deadline + target);
        wait
    }

    /// Paces the end of a presented frame. No-op when `fps_limit == 0` (Unlimited).
    pub fn pace(&mut self) {
        if self.fps_limit == 0 {
            self.next_deadline = None;
            return;
        }
        let now = Instant::now();
        let Some(wait) = self.plan_step(now) else {
            return;
        };
        let deadline = now + wait;
        while let Some(rem) = deadline.checked_duration_since(Instant::now()) {
            if rem > self.sleep_margin {
                let sleep_dur = rem - self.sleep_margin;
                let t0 = Instant::now();
                std::thread::sleep(sleep_dur);
                let actual = t0.elapsed();
                if actual > sleep_dur + std::time::Duration::from_micros(500) {
                    let overshoot = actual - sleep_dur;
                    self.sleep_margin = self
                        .sleep_margin
                        .max(overshoot + std::time::Duration::from_micros(500))
                        .min(std::time::Duration::from_millis(16));
                }
            } else {
                std::hint::spin_loop();
            }
        }
    }
}

struct Active {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    supported_present_modes: Vec<wgpu::PresentMode>,
    gpu: Gpu,
}

impl Drop for Active {
    fn drop(&mut self) {
        // Wait for any in-flight GPU work to drain before `surface` drops, preventing Vulkan
        // `Swapchain::release_resources` double-panics during unwind or device-lost recovery.
        let _ = self.gpu.device.poll(wgpu::PollType::Wait);
    }
}

pub type OnFrame = Box<dyn FnMut(&Scene, &Camera, Option<&Play>)>;

/// The game's window closed for the main menu (`Request::MainMenu`): main.rs ends the process with the main menu's exit code, which
/// the menu process that started the game waits for (newgame.rs `MAIN_MENU_EXIT`).
pub static LEFT_TO_MENU: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the game's window closed for the main menu (`LEFT_TO_MENU`).
pub fn left_to_menu() -> bool {
    LEFT_TO_MENU.load(std::sync::atomic::Ordering::Relaxed)
}

/// Resets `LEFT_TO_MENU` before starting a new in-process gameplay session on the shared window.
pub fn reset_left_to_menu() {
    LEFT_TO_MENU.store(false, std::sync::atomic::Ordering::Relaxed);
}

pub struct Viewer {
    pub scene: Scene,
    pub camera: Camera,
    pub options: Options,
    pub title: String,
    pub play: Option<Play>,
    /// A world that runs beside the view (redemption --scripts: the simulation's scripts and
    /// actions), told each frame's seconds; it moves what it moves in the scene.
    pub world: Option<Box<dyn FnMut(f32, &mut Scene)>>,
    /// Loads the module a transition leads to (player.rs; redemption main sets it).
    pub load_module: Option<crate::player::LoadModule>,
    /// F4: saves the game as --play has it (redemption main sets it); the line to print.
    pub save_game: Option<SaveGame>,
    /// The save screen's Load: a slot loaded in place of the scene (redemption main sets it).
    pub load_save: Option<crate::player::LoadSave>,
    /// The save screen's Save, and F4 with --saves: the game written into a slot.
    pub save_slot: Option<crate::player::SaveSlot>,
    /// F4 quicksaves into the saves folder's slot 0 (--saves given).
    pub quicksave: bool,
    /// Called once a frame after the step, with the scene, the camera and --play's state
    /// (redemption main sets it for --sound: the listener and the area's sound).
    pub on_frame: Option<OnFrame>,
    /// Drains queued `sound_calls` synchronously when a movie/cutscene takeover starts or finishes,
    /// since the takeover draw path returns before `on_frame`.
    pub flush_sound: Option<Box<dyn FnMut(&Scene)>>,
    /// Stops non-music area ambience/loops/voices while keeping continuous music playing through loading.
    pub prepare_load_sound: Option<Box<dyn FnMut()>>,
    /// Switches area audio to the destination module (preserving playback position on identical tracks).
    pub enter_sound: Option<Box<dyn FnMut(&str)>>,
    /// True only when left mouse button was pressed while the loading screen was already waiting,
    /// so releasing a movement click held into a loading zone cannot prematurely dismiss the screen.
    loading_click_down: bool,
    /// A GUI over the scene (overlay.rs; redemption HUD and conversation window): it gets the
    /// input first and is drawn after the scene.
    pub overlay: Option<Box<dyn Overlay>>,
    /// Optional opt-in Redeemed combat playtest & controls menu hook (`None` in vanilla mode).
    pub playtest: Option<Box<dyn PlaytestHook>>,
    /// Optional persistence callback invoked when the player toggles Redeemed Combat via hotkey
    /// (`F7`) so `[Mods] RedeemedCombat` stays synced in user `mods.ini`.
    pub on_redeemed_toggle_save: Option<Box<dyn FnMut(bool)>>,
    /// Debounce timestamp for live `F7` Action <-> Classic combat switching.
    live_switch_last: Option<Instant>,
    /// Opt-in Tier-3 `.glb` PBR character model overrides (`--redeemed-pack` `[models]`).
    pub redeemed_models: std::collections::HashMap<String, std::path::PathBuf>,
    /// Subtle window title suffix reported by `playtest` (empty in vanilla mode).
    playtest_title: String,
    /// Cached simulation snapshot last synced into `playtest` (avoids redundant churn).
    last_sim_snap: Option<SimPartySnapshot>,
    /// Elapsed seconds since the last periodic `SimPartySnapshot` sync.
    sim_snap_elapsed: f32,
    /// Forces an immediate `SimPartySnapshot` refresh on the next frame (e.g. after closing a GUI/dialog).
    sim_snap_dirty: bool,
    /// Previous frame's `ui_capturing` state so leaving a GUI/dialog immediately refreshes stats/gear/hostiles.
    was_ui_capturing: bool,
    /// Tracks whether `AreaCall::Battle(true)` is currently active for `self.playtest`.
    playtest_battle_music: bool,
    /// A movie (or the like) in the window in place of the scene.
    takeover: Option<Box<dyn Takeover>>,
    /// First-class 3D Phase D arcade host (1-lap Podracer Swoop Circuit & Jedi Starfighter
    /// space combat) owned directly by `Viewer` so launching works identically in Classic Combat,
    /// Redeemed Combat, and strict Vanilla mode without ever softlocking behind `is_live_enabled`.
    arcade: crate::phase_d_arcade::PhaseDArcadeHost,
    /// Keeps the swapchain pure cinema black for a few handoff frames right after a campaign
    /// space-combat fade-to-black so stale `421dxn` / `505ond` turret geometry NEVER flashes
    /// before the Dxun escape/landing Bink movies (`OndScn03` + `OndMov03`) start playing!
    arcade_black_handoff: u8,
    /// A module move the overlay's simulation handed over while its movies were still to play:
    /// taken once they are over (`Overlay::movies_pending`).
    pending_travel: Option<tsl_sim::transition::Destination>,
    active: Option<Active>,
    /// Kept separate from `active` so a live GPU driver update / device loss can recreate
    /// `Instance + Surface + Gpu` without destroying the OS window or losing game state.
    window: Option<Arc<Window>>,
    /// True while the window is minimized (0x0 inner size): skips swapchain configure/present.
    minimized: bool,
    /// Backoff deadline before retrying GPU recreation after a driver reset.
    gpu_retry_at: Option<Instant>,
    /// Remembered V-Sync preference across GPU recreations.
    vsync: bool,
    /// Active FPS cap (`0 = Unlimited`, or `30` / `60` / `120` / `144`), initialized from
    /// `overlay.fps_limit()` and updated live via `RendererRestart`.
    fps_limit: u32,
    /// Precision hybrid sleep + spin frame pacer (`0` = pure zero-wait uncapped rendering).
    frame_pacer: FramePacer,
    /// Dedicated 60 Hz frame pacer for full-window movie/cutscene takeovers so unlocked
    /// `FpsLimit=0` (`Mailbox`/`Immediate`) swapchains never spin at 1,500+ FPS and starve
    /// background video/PNG decoder threads.
    takeover_pacer: FramePacer,
    /// The overlay asked for the main menu (`Request::MainMenu`): the window closes after this frame's requests.
    leave_to_menu: bool,
    instance: wgpu::Instance,
    keys: HashSet<KeyCode>,
    /// The controller (gamepad.rs; None: none found or --no-pad) and its last frame.
    pub pad: Option<Box<dyn crate::gamepad::Pad>>,
    pad_last: crate::gamepad::PadFrame,
    /// Latched left-stick menu direction `(x, y)` in `-1..=1` for GUI/Dialog navigation (R2-12).
    pad_stick_dir: (i8, i8),
    /// Latched analog trigger state `(LT, RT)` for rising-edge party-leader switching.
    pad_triggers_down: (bool, bool),
    /// The standalone input layer fed beside the viewer's own input (exo_backend.rs; redemption main sets it with --play).
    pub exo: Option<crate::exo_backend::ExoFeed>,
    looking: bool,
    look_raw: bool,
    /// : the left button held ( sets it on a press, clears it on the
    /// release); with mouse look it drives forward (input::mouse_drive). `mouse_driving` is whether it did
    /// last frame (its log line).
    left_held: bool,
    mouse_driving: bool,
    /// The module camera's field of view (the camera style's, as the load gives it): --play's camera takes it
    /// back when a conversation's camera, which has its own, lets go ([`play_like`]).
    play_fov: f32,
    /// The mouse's travel since the last frame while looking (mouse look's input).
    mouse: Vec2,
    last: Instant,
    paused: bool,
    /// The focus's pause (the server's pause state 2: DeactivateRenderWindow and
    /// ActivateRenderWindow, focus.rs), apart from the player's own (`paused`); only when
    /// `focus_pause` is on.
    focus: crate::focus::State,
    focus_paused: bool,
    /// The setting: pause the game while the window is in the background, as the engine does. Off
    /// unless redemption main turns it on (focus.rs `pause_setting`: --focus-pause, the ini's
    /// `[Game Options] PauseOnFocusLoss`, TSL_FOCUS_PAUSE).
    pub focus_pause: bool,
    shots: u32,
    /// Frames since `fps_since`, for the title's frame rate.
    frames: u32,
    fps_since: Instant,
    /// The mouse cursor the overlay asked for, applied when the event loop is at hand.
    cursor_pending: Option<crate::overlay::WindowCursor>,
    /// The cursor is confined to the window (`WindowCursor::Grabbed`).
    cursor_grabbed: bool,
    /// A warp of the system cursor (x, y from the window's bottom) the window applies in about_to_wait.
    warp_pending: Option<(i32, i32)>,
    /// Zero-allocation live runtime performance, hitch, save, load, and asset-integrity telemetry.
    telemetry: crate::perf_telemetry::PerfTelemetry,
    last_step_ui_sim_ms: f32,
    last_step_play_ms: f32,
    last_step_scene_ms: f32,
    /// Graceful live hot-reload resume context populated by `main.rs` for interactive gameplay.
    pub hot_reload_ctx: Option<crate::hot_reload::ResumeContext>,
    /// True while a native save write is in flight (prevents mid-save hot-reload interruption).
    save_in_progress: bool,
    /// Wall-clock timestamp of the most recent `.pr_hot_reload_request` sentinel check.
    hot_reload_last_poll: Instant,
    /// First time the active `.pr_hot_reload_request` was observed (for transient retry deadline).
    hot_reload_first_seen: Option<Instant>,
    /// Set once a hot-reload snapshot is verified and `.pr_hot_reload_ready` is written.
    hot_reload_exit: bool,
}

impl Viewer {
    /// The module camera's field of view (see `play_fov`).
    pub fn set_play_fov(&mut self, fov: f32) {
        self.play_fov = fov;
    }

    /// Current overlay input class and `(in_dialog, ui_capturing)` gate flags.
    /// Includes loading screens, minigames, active cutscenes, and blackout fades so Redeemed HUD
    /// and combat inputs never leak over modal states.
    fn overlay_input_state(&self) -> (crate::gamepad::Class, bool, bool) {
        let class = self.overlay.as_deref().map_or(crate::gamepad::Class::Play, |o| o.input_class());
        let (in_dialog, mut ui_capturing) = classify_overlay_input(class);
        if self.overlay.as_deref().is_some_and(|o| o.suppress_overlay_hud()) {
            ui_capturing = true;
        }
        (class, in_dialog, ui_capturing)
    }

    fn is_freelook_active(&self) -> bool {
        self.play
            .as_ref()
            .is_some_and(|p| matches!(p.modes.other, Some(crate::camera_view::Other::FreeLook(_))))
    }

    /// Enters or exits first-person free-look camera (`CapsLock` / `R3` outside combat),
    /// synchronizing the active leader's `appearance.2da` `freelookeffect` (e.g., T3-M4's
    /// vanilla blue camera filter) and hiding/restoring the player mesh cleanly.
    pub fn set_free_look(&mut self, enable: bool) {
        let active = self.is_freelook_active();
        if active == enable {
            return;
        }
        if enable {
            let server = self.overlay.as_deref().and_then(|o| o.walking_area());
            if let Some(play) = self.play.as_mut().filter(|p| p.driving) {
                println!("{}", play.caps_lock(&self.scene, server));
            }
        } else if let Some(play) = self.play.as_mut()
            && matches!(play.modes.other, Some(crate::camera_view::Other::FreeLook(_)))
        {
            play.modes.other = None;
            println!("free look off: the follow camera");
        }
        let now_active = self.is_freelook_active();
        if let Some(o) = self.overlay.as_mut() {
            o.set_freelook_active(now_active);
        }
    }

    /// Toggles first-person free-look camera (`CapsLock` / `R3` outside combat).
    pub fn toggle_free_look(&mut self) {
        let want = !self.is_freelook_active();
        self.set_free_look(want);
    }

    /// Applies an atomic live Action <-> Classic combat mode switch on `self.playtest` and syncs
    /// HUD visibility, companion ownership, battle music, window title, overlay options, and optional
    /// `mods.ini` persistence.
    pub fn apply_live_combat_mode(&mut self, enabled: bool, announce: bool, persist: bool) {
        if self.playtest.is_none() {
            return;
        }
        // Never leave the player stranded in Free Camera, a stale route, or CapsLock free-look
        // when switching combat modes mid-combat (`F7` or Options -> Mods).
        if let Some(p) = self.play.as_mut() {
            if !p.driving {
                p.driving = true;
                println!("playing (combat mode switch exited free camera)");
            }
            p.route = None;
            p.view_override = None;
        }
        self.set_free_look(false);
        let Some(pt) = self.playtest.as_mut() else {
            return;
        };
        if pt.is_live_enabled() == enabled {
            if let Some(o) = self.overlay.as_mut() {
                o.set_redeemed_combat_active(enabled, true);
            }
            self.sync_overlay_hud_flags();
            return;
        }
        // Flush pending kills, PC HP/FP, and damaged enemy HP back into `tsl-sim` BEFORE switching to Classic
        // so toggling `F7` mid-fight preserves exact kills, damage, and Force expenditure seamlessly!
        if !enabled {
            let kills = pt.take_sim_kills();
            let surrenders = pt.take_sim_surrenders();
            let polar_ko = pt.take_polar_vision_ko_request();
            let ring_ko = pt.take_unarmed_ring_ko_request();
            let vitals = pt.take_sim_vitals_sync();
            let enemy_hps = pt.take_sim_enemy_hp_sync();
            if let Some(o) = self.overlay.as_mut() {
                if polar_ko {
                    let _ = o.abort_polar_vision_ko(&mut self.scene, self.play.as_mut());
                }
                if ring_ko {
                    let _ = o.abort_unarmed_ring_ko(&mut self.scene, self.play.as_mut());
                }
                for surr_id in surrenders {
                    o.trigger_sim_boss_surrender(surr_id, &mut self.scene);
                }
                for killed_id in kills {
                    o.kill_sim_creature(killed_id, &mut self.scene);
                }
                if let Some((sim_id, hp, fp)) = vitals {
                    o.sync_pc_vitals(sim_id, hp, fp);
                    sync_snap_vitals_from_server(self.last_sim_snap.as_mut(), o.server(), sim_id);
                }
                for (eid, ehp) in enemy_hps {
                    o.sync_enemy_hp(eid, ehp);
                }
            }
        }
        pt.set_live_enabled(enabled, announce, &mut self.scene, self.play.as_mut());
        self.scene.sabers.set_redeemed_trails(enabled);
        let (_, _, ui_capturing) = self.overlay_input_state();
        if !ui_capturing {
            self.paused = false;
        }
        if !enabled {
            if self.playtest_battle_music {
                self.playtest_battle_music = false;
                crate::sound_calls::push(crate::sound_calls::Call::Area(
                    crate::sound_calls::AreaCall::Battle(false),
                ));
            }
            if !self.playtest_title.is_empty() {
                self.playtest_title.clear();
                if let Some(a) = &self.active {
                    a.window.set_title(&self.title);
                }
            }
            if let Some(o) = self.overlay.as_mut() {
                o.set_external_companions(&[]);
            }
        } else {
            self.last_sim_snap = None;
            self.sim_snap_dirty = true;
        }
        if let Some(o) = self.overlay.as_mut() {
            o.set_redeemed_combat_active(enabled, true);
        }
        self.sync_overlay_hud_flags();
        self.drain_playtest_requests();
        if persist
            && let Some(save_cb) = self.on_redeemed_toggle_save.as_mut()
        {
            save_cb(enabled);
        }
    }

    /// Synchronizes both full-HUD suppression (`wants_combat_hud`), bottom-left action-bar-only
    /// replacement (`wants_hide_vanilla_action_bar`), and active combat chrome suppression into `Overlay`.
    fn sync_overlay_hud_flags(&mut self) {
        let floating_dmg = self.overlay.as_ref().is_none_or(|o| o.floating_damage_numbers_enabled());
        if let Some(pt) = self.playtest.as_mut() {
            pt.set_floating_damage_numbers_enabled(floating_dmg);
        }
        let hide_vanilla_hud = self.playtest.as_ref().is_some_and(|p| p.is_live_enabled() && p.wants_combat_hud());
        let hide_vanilla_action_bar = self.playtest.as_ref().is_some_and(|p| p.is_live_enabled() && p.wants_hide_vanilla_action_bar());
        let engaged = self.playtest.as_ref().is_some_and(|p| p.is_live_enabled() && p.in_active_combat());
        if let Some(o) = self.overlay.as_mut() {
            o.set_hide_vanilla_hud(hide_vanilla_hud);
            o.set_hide_vanilla_action_bar(hide_vanilla_action_bar);
            o.set_redeemed_combat_engaged(engaged);
        }
    }

    /// Drains pending bark, medical/consumable item, mine placement, and Mandalore implant requests
    /// from `self.playtest` and dispatches them into the active `Overlay`.
    fn drain_playtest_requests(&mut self) {
        let (bark, medpac, mine, grenade, implant, shield_charges, break_stealth) = match self.playtest.as_mut() {
            Some(pt) => (
                pt.take_bark_request(),
                pt.take_medpac_use_request(),
                pt.take_mine_use_request(),
                pt.take_grenade_use_request(),
                pt.take_mandalore_implant_request(),
                pt.take_shield_charge_consume_requests(),
                pt.take_break_stealth_request(),
            ),
            None => return,
        };
        if let Some(o) = self.overlay.as_mut() {
            if let Some((text, dur)) = bark {
                o.show_bark(&text, dur);
            }
            if let Some(resref) = medpac
                && o.use_medical_item(&resref)
            {
                self.sim_snap_dirty = true;
            }
            if let Some(resref) = mine
                && o.use_mine_item(&resref)
            {
                self.sim_snap_dirty = true;
            }
            if let Some(resref) = grenade
                && o.consume_grenade_item(&resref)
            {
                self.sim_snap_dirty = true;
            }
            if let Some(idx) = implant
                && o.set_mandalore_implant(idx)
            {
                self.sim_snap_dirty = true;
            }
            for slot in shield_charges {
                if o.consume_equipped_shield_charge(slot) {
                    self.sim_snap_dirty = true;
                }
            }
            if break_stealth && o.break_pc_stealth() {
                self.sim_snap_dirty = true;
            }
        }
    }

    /// Opens the 7-tab Redemption Settings menu from vanilla `Options -> Redemption`, first syncing
    /// any just-changed vanilla difficulty/options snapshot and priming `pad_prev` so a held
    /// controller `A` / `Start` press can never immediately trigger a Tab-1 rebind.
    fn open_redemption_menu(&mut self) {
        self.sync_playtest_snapshot(false);
        let pad_frame = self.pad.is_some().then_some(self.pad_last);
        if let Some(pt) = self.playtest.as_mut() {
            if let Some(ref f) = pad_frame {
                pt.sync_pad_frame_silent("", None, f);
            }
            pt.open_controls_menu(&mut self.scene, self.play.as_mut());
        }
    }

    /// Rebuilds the live [`SimPartySnapshot`] from `self.overlay.server()` and pushes it into
    /// `self.playtest` when changed (or unconditionally when `force` is `true`).
    fn sync_playtest_snapshot(&mut self, force: bool) {
        if !self.playtest.as_ref().is_some_and(|pt| pt.is_live_enabled()) {
            return;
        }
        let Some(server) = self.overlay.as_deref().and_then(|o| o.server()) else {
            return;
        };
        let pc_inst = self.play.as_ref().and_then(|p| p.instance);
        let Some(snap) = SimPartySnapshot::from_server(server, &self.scene, pc_inst) else {
            return;
        };
        if force || self.last_sim_snap.as_ref() != Some(&snap) {
            let first_sync = self.last_sim_snap.is_none();
            if let Some(pt) = self.playtest.as_mut() {
                pt.sync_sim_snapshot(&snap);
                if first_sync
                    && let Some(o) = self.overlay.as_mut()
                {
                    o.sync_force_wheel_globals(true, pt.as_mut());
                }
            }
            self.last_sim_snap = Some(snap);
        }
    }

    pub fn new(scene: Scene, camera: Camera, options: Options, title: String) -> Viewer {
        let play_fov = camera.fov;
        Viewer {
            leave_to_menu: false,
            scene,
            camera,
            options,
            title,
            play: None,
            world: None,
            load_module: None,
            save_game: None,
            load_save: None,
            save_slot: None,
            quicksave: false,
            on_frame: None,
            flush_sound: None,
            prepare_load_sound: None,
            enter_sound: None,
            loading_click_down: false,
            overlay: None,
            playtest: None,
            on_redeemed_toggle_save: None,
            live_switch_last: None,
            redeemed_models: std::collections::HashMap::new(),
            playtest_title: String::new(),
            last_sim_snap: None,
            sim_snap_elapsed: 0.0,
            sim_snap_dirty: true,
            was_ui_capturing: false,
            playtest_battle_music: false,
            takeover: None,
            arcade: crate::phase_d_arcade::PhaseDArcadeHost::new(),
            arcade_black_handoff: 0,
            pending_travel: None,
            active: None,
            window: None,
            minimized: false,
            gpu_retry_at: None,
            vsync: true,
            fps_limit: 0,
            frame_pacer: FramePacer::new(0),
            takeover_pacer: FramePacer::new(60),
            instance: crate::gpu::preferred_wgpu_instance(),
            keys: HashSet::new(),
            pad: None,
            pad_last: crate::gamepad::PadFrame::default(),
            pad_stick_dir: (0, 0),
            pad_triggers_down: (false, false),
            exo: None,
            looking: false,
            look_raw: false,
            left_held: false,
            mouse_driving: false,
            play_fov,
            mouse: Vec2::ZERO,
            last: Instant::now(),
            paused: false,
            focus: crate::focus::State::default(),
            focus_paused: false,
            focus_pause: false,
            shots: 0,
            frames: 0,
            fps_since: Instant::now(),
            cursor_pending: None,
            cursor_grabbed: false,
            warp_pending: None,
            telemetry: crate::perf_telemetry::PerfTelemetry::new(),
            last_step_ui_sim_ms: 0.0,
            last_step_play_ms: 0.0,
            last_step_scene_ms: 0.0,
            hot_reload_ctx: None,
            save_in_progress: false,
            hot_reload_last_poll: Instant::now(),
            hot_reload_first_seen: None,
            hot_reload_exit: false,
        }
    }

    pub fn run(mut self) -> Result<(), String> {
        crate::winit_loop::run(&mut self)
    }

    fn loading_waiting(&self) -> bool {
        self.overlay.as_deref().is_some_and(|o| o.loading_waiting())
    }

    fn confirm_loading_screen(&mut self) {
        if !self.loading_waiting() {
            return;
        }
        if let Some(o) = self.overlay.as_mut() {
            o.loading_confirm();
        }
        self.loading_click_down = false;
        self.keys.clear();
        self.left_held = false;
        self.mouse = Vec2::ZERO;
        self.last = Instant::now();
    }

    /// Mouse look as ProcessInput takes it:, inverted by CClientOptions +8 bit 1
    /// ("Mouse Look") outside input classes 2 and 3 (the overlay's answer; never for the free
    /// camera). The overlay hears of each change.
    fn update_look(&mut self) {
        let driving = self.play.as_ref().is_some_and(|p| p.driving);
        let inverted = driving && self.overlay.as_ref().is_some_and(|o| o.mouse_look_inverted());
        let look = self.look_raw != inverted;
        if look != self.looking {
            self.looking = look;
            self.mouse = Vec2::ZERO;
            if let Some(o) = self.overlay.as_mut() {
                o.mouse_look(look);
            }
        }
    }

    /// DeactivateRenderWindow / ActivateRenderWindow (focus.rs) on winit's Focused: the game paused
    /// while the window is in the background (unless it was paused that way before), the input
    /// off and on. Only with the setting on (`focus_pause`); without it the game runs on in the
    /// background, which is the standalone's default and not the game's behaviour.
    fn focus_changed(&mut self, gained: bool) {
        if !self.focus_pause {
            return;
        }
        let mut host = ViewerFocus { paused: &mut self.focus_paused, gamma: self.options.gamma };
        if gained {
            crate::focus::activate(&mut self.focus, &mut host);
        } else {
            crate::focus::deactivate(&mut self.focus, &mut host, 0);
        }
    }

    fn flush_arcade_completion(&mut self) {
        let mut drained = false;
        while let Some(done) = self.arcade.take_completion() {
            drained = true;
            let campaign_handoff = matches!(
                done,
                crate::phase_d_arcade::ArcadeCompletion::Starfighter {
                    campaign_segment: Some(_),
                    ..
                }
            );
            let out = match done {
                crate::phase_d_arcade::ArcadeCompletion::Swoop { track, league, place, best_lap_s } => {
                    tsl_sim::phase_d::ArcadeOutcome::Swoop { track, league, place, best_lap_s }
                }
                crate::phase_d_arcade::ArcadeCompletion::Starfighter {
                    mission,
                    won,
                    score,
                    final_loadout,
                    restock_spent,
                    loot_credits,
                    fighter_loot_drops,
                    neutral_loot_drops,
                    ace_killed,
                    escaped_to_dxun,
                    dark_side_points,
                    ambush_resolution,
                    contraband_pods,
                    frigates_disarmed,
                    campaign_segment,
                } => tsl_sim::phase_d::ArcadeOutcome::Starfighter {
                    mission,
                    won,
                    score,
                    final_loadout,
                    restock_spent,
                    loot_credits,
                    fighter_loot_drops,
                    neutral_loot_drops,
                    ace_killed,
                    escaped_to_dxun,
                    dark_side_points,
                    ambush_resolution,
                    contraband_pods,
                    frigates_disarmed,
                    campaign_segment,
                },
                crate::phase_d_arcade::ArcadeCompletion::Citadel(res) => {
                    tsl_sim::phase_d::ArcadeOutcome::Citadel(res)
                }
            };
            tsl_sim::phase_d::push_arcade_outcome(out);
            if campaign_handoff {
                self.arcade_black_handoff = 8;
            }
        }
        if drained {
            self.keys.clear();
            self.left_held = false;
            self.look_raw = false;
            self.sim_snap_dirty = true;
            self.last = Instant::now();
        }
    }

    fn step(&mut self) {
        // Clock rule (frame_clock.rs): a window keeps the game's wall clock; the game's main loop reads GetHighResolutionTimer.
        let now = Instant::now();
        // The wall clock's reading for what runs on it (the conversation's input holds), before the returns below:
        // a movie's time and a waiting module move's count as the game's timer counts them.
        if let Some(o) = self.overlay.as_mut() {
            o.wall_clock();
        }
        if self.takeover.is_some() {
            // The world waits (the script thread is in WaitForMovie).
            if let Some(pt) = self.playtest.as_mut() {
                pt.set_interact_prompt(None);
            }
            self.last = now;
            return;
        }
        if let Some(req) = tsl_sim::phase_d::take_pending_arcade_launch() {
            self.arcade.launch(req);
            self.keys.clear();
            self.left_held = false;
            self.look_raw = false;
            self.update_look();
        }
        if !self.arcade.is_active()
            && let Some(req) = tsl_sim::citadel_orbital::take_any_pending_orbital_launch()
        {
            let orbital_state = self
                .overlay
                .as_deref()
                .and_then(|o| o.server())
                .map(tsl_sim::citadel_orbital::read_orbital_state_server)
                .unwrap_or_default();
            self.arcade
                .launch_citadel(req.kind, orbital_state, Some(req.origin));
            self.keys.clear();
            self.left_held = false;
            self.look_raw = false;
            self.update_look();
        }
        if self.arcade.is_active() {
            let arcade_dt = (now - self.last).as_secs_f32().min(0.1);
            self.last = now;
            if let Some(pad) = self.pad.as_mut()
                && let Some(frame) = pad.poll()
            {
                self.pad_last = frame;
                let _ = self.arcade.on_pad(&frame);
            }
            self.arcade.step(arcade_dt);
            if let Some(pad) = self.pad.as_mut()
                && let Some((left, right, ms)) = self.arcade.take_rumble()
            {
                pad.rumble(left, right, ms);
            }
            self.flush_arcade_completion();
            return;
        }
        if self.loading_waiting() {
            // Loading is complete and holding on the load screen artwork/hint until the player
            // presses A / Start / Space / Enter / Click. Poll only controller confirm; freeze sim.
            if let Some(pt) = self.playtest.as_mut() {
                pt.set_interact_prompt(None);
            }
            let _ = self.poll_pad();
            self.last = now;
            return;
        }
        let pt_scale = self.playtest.as_ref().map_or(1.0, |p| p.time_scale());
        let dt = (now - self.last).as_secs_f32().min(0.1) * self.overlay.as_ref().map_or(1.0, |o| o.time_scale()) * pt_scale;
        self.last = now;
        // A module move that waited for the movies before it (PlayMovie, then StartNewModule):
        // they are over, so it goes now.
        // Until then the world waits, as for a takeover (the next redraw starts the movie).
        if self.pending_travel.is_some() {
            if let Some(pt) = self.playtest.as_mut() {
                pt.set_interact_prompt(None);
            }
            if self.overlay.as_ref().is_some_and(|o| o.movies_pending()) {
                return;
            }
            if let Some(destination) = self.pending_travel.take() {
                println!("transition: the movies before it are over: to {}", destination.module);
                self.go_to(&destination);
            }
            return;
        }
        if let Some(enabled) = self.overlay.as_mut().and_then(|o| o.take_redeemed_combat_toggle()) {
            self.apply_live_combat_mode(enabled, true, false);
        }
        if self.overlay.as_mut().is_some_and(|o| o.take_open_redemption_menu_request()) {
            self.open_redemption_menu();
        }
        self.sync_overlay_hud_flags();
        let shift = self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight);
        let pad = self.poll_pad_dt(dt);
        // Drain any bark / consumable / mine / implant requests triggered by input (keyboard or pad)
        // BEFORE `o.frame` runs so `tsl-sim` processes their spell impact / action on this exact frame!
        self.drain_playtest_requests();
        // Paused by the player (Space, the automatic pauses, a box's SetPausedByCombat: one state, the server's pause
        // state 2) or by the focus.
        // Clear Space-pause / combat auto-pause whenever a conversation, cutscene dialog, or
        // turret minigame is up; otherwise `paused` halts `sim.frame` and `minigame_frame` while
        // dialogue/minigame swallows Space (minigames use their own Escape/Start `minigame_paused`).
        if self.paused && self.overlay.as_ref().is_some_and(|o| o.in_conversation() || o.input_class() == crate::gamepad::Class::MiniGame) {
            self.paused = false;
        }
        if let Some(o) = self.overlay.as_mut() {
            o.pause_state(self.paused, self.focus_paused);
        }
        let menu_open = self.playtest.as_ref().is_some_and(|p| p.menu_open());
        let sticks_captured = self.playtest.as_ref().is_some_and(|p| p.captures_sticks());
        let paused = self.paused || self.focus_paused || menu_open || self.overlay.as_ref().is_some_and(|o| o.holds_pause());
        if !paused
            && let Some(world) = self.world.as_mut()
        {
            world(dt, &mut self.scene);
        }
        // The options screens or a conversation may have changed what mouse look is.
        self.update_look();
        // Before `o.frame` mirrors creatures, tell `PlaySim` which party companions are currently
        // owned by the real-time combat controller so `mirror_creatures` never fights them.
        if let (Some(o), Some(pt)) = (self.overlay.as_mut(), self.playtest.as_ref()) {
            let overrides = pt.active_combat_companions();
            o.set_external_companions(&overrides);
        }
        // The overlay (the HUD and the conversation window) runs its simulation first and may
        // take the keys and the camera.
        self.last_step_ui_sim_ms = 0.0;
        self.last_step_play_ms = 0.0;
        self.last_step_scene_ms = 0.0;
        let t_ui_sim = Instant::now();
        if let Some(o) = self.overlay.as_mut() {
            let flags = self
                .playtest
                .as_ref()
                .map_or_else(RedeemedPlayerCombatFlags::default, |pt| pt.player_combat_flags());
            o.set_telos_runtime_view(self.camera.position, flags);
        }
        let framed = match self.overlay.as_mut() {
            Some(o) => o.frame(dt, &mut self.scene, self.play.as_mut(), paused),
            None => {
                // Standalone viewer (no `PlaySim` overlay): still bridge footstep water ripples into GPU ocean!
                for r in self.scene.drain_water_ripples() {
                    crate::gpu::telos_surface::push_water_ripple_aged(
                        r.world_xy,
                        r.age_s,
                        r.time_s,
                        r.strength,
                    );
                }
                Framed::default()
            }
        };
        self.last_step_ui_sim_ms = t_ui_sim.elapsed().as_secs_f32() * 1000.0;
        if let Some(enabled) = self.overlay.as_mut().and_then(|o| o.take_redeemed_combat_toggle()) {
            self.apply_live_combat_mode(enabled, true, false);
        }
        if self.overlay.as_mut().is_some_and(|o| o.take_open_redemption_menu_request()) {
            self.open_redemption_menu();
            self.sync_overlay_hud_flags();
        }
        if let Some(g) = framed.gamma {
            self.options.gamma = g;
        }
        if let Some(on) = framed.glow {
            self.options.glow = on;
        }
        // The standalone input layer's frame: the pad's state, then GetEvents for the class the client would ask for (the
        // GUI's while the overlay has the input, else the play class).
        if let Some(exo) = self.exo.as_mut() {
            exo.pad(self.pad.as_ref().map(|_| crate::exo_backend::PadSnapshot::from(&self.pad_last)));
            exo.frame(if framed.captured { 2 } else { 0 });
        }
        if let Some(on) = framed.soft_shadows {
            println!("soft shadows: {}", if on { "on" } else { "off" });
            self.options.soft_shadows = on;
        }
        if self.overlay.as_mut().is_some_and(|o| o.take_pause_toggle()) {
            // A box's or a script's pause request carried out (TogglePauseRequest): the same pause Space toggles.
            self.paused = !self.paused;
            println!("pause: the game {} (a box's or a script's SetPausedByCombat, toggled at the client frame)", if self.paused { "paused" } else { "goes on" });
        }
        if framed.pause && !self.paused {
            // The game's automatic pause (SetAutoPaused): Space unpauses.
            self.paused = true;
        }
        let (_, in_dialog, ui_capturing) = self.overlay_input_state();
        if self.was_ui_capturing && !ui_capturing {
            self.sim_snap_dirty = true;
        }
        self.was_ui_capturing = ui_capturing;
        if let Some(pt) = self.playtest.as_mut() {
            pt.set_overlay_state(in_dialog, ui_capturing);
        }
        self.sim_snap_elapsed += dt;
        let pc_needs_sync = self
            .overlay
            .as_deref()
            .and_then(|o| o.server())
            .is_some_and(|s| sim_snapshot_needs_immediate_sync(s, self.last_sim_snap.as_ref()));
        if self.playtest.is_some()
            && (self.sim_snap_dirty || pc_needs_sync || self.last_sim_snap.is_none() || self.sim_snap_elapsed >= 0.15)
        {
            self.sim_snap_dirty = false;
            self.sim_snap_elapsed = 0.0;
            self.sync_playtest_snapshot(false);
            if let Some(enabled) = self.overlay.as_mut().and_then(|o| o.take_redeemed_combat_toggle()) {
            self.apply_live_combat_mode(enabled, true, false);
        }
        if self.overlay.as_mut().is_some_and(|o| o.take_open_redemption_menu_request()) {
            self.open_redemption_menu();
        }
        self.sync_overlay_hud_flags();
        }
        // Automatically exit first-person free-look if combat starts or a modal GUI/conversation opens.
        if self.is_freelook_active()
            && (framed.captured
                || ui_capturing
                || in_dialog
                || self.playtest.as_ref().is_some_and(|pt| pt.is_live_enabled() && pt.wants_combat_hud()))
        {
            self.set_free_look(false);
        }
        if let Some(play) = self.play.as_mut().filter(|p| p.driving) {
            let captured = framed.captured || sticks_captured;
            let in_freelook = matches!(play.modes.other, Some(crate::camera_view::Other::FreeLook(_)));
            let held = |key: KeyCode| if !captured && self.keys.contains(&key) { 1.0 } else { 0.0 };
            // W/S and Z/C are the drive's UpDown and LeftRight; A/D the camera's rotate keys;
            // the right button held, mouse look.
            let mut input = Vec2::new(held(KeyCode::KeyC) - held(KeyCode::KeyZ), held(KeyCode::KeyW) - held(KeyCode::KeyS));
            let keyed = input != Vec2::ZERO;
            // The pad's left stick drives as the keys do (its right stick turns the camera below); a keyed drive wins.
            if !keyed && !captured {
                input = Vec2::new(pad.drive.0, pad.drive.1);
            }
            // ProcessInput's both buttons: mouse look and the left button held push the drive forward.
            let (look, left) = (self.looking && !captured, self.left_held && !captured);
            let forward = crate::input::mouse_drive(input.y, look, left);
            // The rule took the drive (not when S pushes backward).
            let driving = look && left && forward == 1.0;
            if driving != self.mouse_driving {
                self.mouse_driving = driving;
                println!("{}", crate::input::mouse_drive_line(driving));
            }
            if driving && !keyed {
                // Prevent controller left-stick drift from pulling sideways during double-mouse-button forward drive.
                input.x = 0.0;
            }
            input.y = forward;
            let mouse = std::mem::take(&mut self.mouse);
            if in_freelook {
                // First-person free-look holds the character in place while Mouse / Right Stick /
                // WASD smoothly look around 360 degrees and tilt up/down.
                input = Vec2::ZERO;
                let turn_stick = held(KeyCode::KeyD) - held(KeyCode::KeyA) + if captured { 0.0 } else { pad.look.0 };
                let tilt_stick = held(KeyCode::KeyW) - held(KeyCode::KeyS) + if captured { 0.0 } else { pad.look.1 };
                let mouse_fl_tilt = -mouse.y * (MOUSE_LOOK_DEGREES * 0.35) / (60.0 * dt.max(1.0 / 2000.0));
                play.follow_input = FollowInput {
                    mouse_look: false,
                    turn: if captured { 0.0 } else { mouse.x * MOUSE_LOOK_DEGREES + turn_stick * 2.5 },
                    tilt: if captured { 0.0 } else { mouse_fl_tilt + tilt_stick * 1.4 },
                    axis: 0.0,
                    target_position: None,
                };
            } else {
                // Vertical tilt in StickCamera::orientation multiplies `tilt` by `tilt_rate (100) * dt`;
                // divide raw mouse-pixel delta by `100 * dt` so mouse tilt stays frame-rate independent
                // all the way up to 2,000+ FPS (unlimited mode).
                let mouse_tilt = mouse.y * (MOUSE_LOOK_DEGREES * 0.35) / (100.0 * dt.max(1.0 / 2000.0));
                let pad_yaw_active = !captured && pad.look.0.abs() >= 1e-4;
                play.follow_input = FollowInput {
                    mouse_look: self.looking && !captured && !pad_yaw_active,
                    turn: if captured { 0.0 } else { mouse.x * MOUSE_LOOK_DEGREES },
                    tilt: if captured { 0.0 } else { mouse_tilt - pad.look.1 * PAD_TILT_DEGREES },
                    axis: held(KeyCode::KeyD) - held(KeyCode::KeyA) + if captured { 0.0 } else { pad.look.0 },
                    // The overlay's frame put the combat target where it stands.
                    target_position: play.follow_input.target_position,
                };
            }
            let walking = shift || pad.walk;
            let want_interact = self.playtest.as_mut().is_some_and(|pt| pt.take_interact_door_request());
            if want_interact && !captured && !ui_capturing {
                let line = if play.world.is_server() || self.overlay.is_some() {
                    self.overlay
                        .as_mut()
                        .and_then(|o| o.use_door_ahead(play))
                        .or_else(|| play.use_door(&mut self.scene))
                } else {
                    play.use_door(&mut self.scene)
                };
                if let Some(line) = line {
                    println!("{line}");
                    self.sim_snap_dirty = true;
                }
            }
            let raw_input = self.overlay.as_mut().map_or(input, |o| Vec2::from(o.drive_input(input.into(), dt)));
            if let (Some(pt), Some(o)) = (self.playtest.as_mut(), self.overlay.as_mut()) {
                pt.set_telos_externally_piloted(&o.telos_externally_piloted_sim_ids());
                pt.set_telos_live_context(o.telos_live_hud_context());
                let load_fw = pt.take_force_wheel_globals_dirty();
                if load_fw {
                    o.sync_force_wheel_globals(false, pt.as_mut());
                }
            }
            let input = match self.playtest.as_mut() {
                Some(pt) => pt.pre_play_frame(dt, paused, raw_input, walking, &mut self.scene, play),
                None => raw_input,
            };
            let server = self.overlay.as_deref().and_then(|o| o.walking_area());
            play.view_override = framed.camera.clone();
            let t_play = Instant::now();
            let destination = play.frame(&mut self.scene, input, walking, dt, !paused, server).or_else(|| self.overlay.as_mut().and_then(|o| o.transition()));
            self.last_step_play_ms = t_play.elapsed().as_secs_f32() * 1000.0;
            self.last_step_scene_ms = self.last_step_play_ms;
            if let Some(pt) = self.playtest.as_mut() {
                if let Some(suffix) = pt.post_play_frame(dt, paused, raw_input, &mut self.scene, play, self.pad.as_deref_mut())
                    && suffix != self.playtest_title
                {
                    self.playtest_title = suffix;
                    if let Some(a) = &self.active {
                        a.window.set_title(&format!("{}{}", self.title, self.playtest_title));
                    }
                }
                if pt.take_polar_vision_ko_request()
                    && let Some(o) = self.overlay.as_mut()
                    && o.abort_polar_vision_ko(&mut self.scene, Some(play))
                {
                    self.last_sim_snap = None;
                    self.sim_snap_dirty = true;
                }
                if pt.take_unarmed_ring_ko_request()
                    && let Some(o) = self.overlay.as_mut()
                    && o.abort_unarmed_ring_ko(&mut self.scene, Some(play))
                {
                    self.last_sim_snap = None;
                    self.sim_snap_dirty = true;
                }
                for surr_id in pt.take_sim_surrenders() {
                    if let Some(o) = self.overlay.as_mut() {
                        o.trigger_sim_boss_surrender(surr_id, &mut self.scene);
                        self.sim_snap_dirty = true;
                    }
                }
                for killed_id in pt.take_sim_kills() {
                    if let Some(o) = self.overlay.as_mut() {
                        o.kill_sim_creature(killed_id, &mut self.scene);
                        self.sim_snap_dirty = true;
                    }
                }
                if let Some((sim_id, hp, fp)) = pt.take_sim_vitals_sync()
                    && let Some(o) = self.overlay.as_mut()
                {
                    o.sync_pc_vitals(sim_id, hp, fp);
                    sync_snap_vitals_from_server(self.last_sim_snap.as_mut(), o.server(), sim_id);
                }
                for (eid, ehp) in pt.take_sim_enemy_hp_sync() {
                    if let Some(o) = self.overlay.as_mut() {
                        o.sync_enemy_hp(eid, ehp);
                    }
                }
                for hit in pt.take_telos_sim_hits() {
                    if let Some(o) = self.overlay.as_mut() {
                        o.on_redeemed_sim_hit(hit, &mut self.scene);
                        self.sim_snap_dirty = true;
                    }
                }
                for push in pt.take_telos_force_pushes() {
                    if let Some(o) = self.overlay.as_mut() {
                        o.on_redeemed_force_push(push, &mut self.scene);
                        self.sim_snap_dirty = true;
                    }
                }
                for stun in pt.take_telos_creature_stuns() {
                    if let Some(o) = self.overlay.as_mut() {
                        o.on_redeemed_creature_stun(stun, &mut self.scene);
                        self.sim_snap_dirty = true;
                    }
                }
                if pt.take_telos_finisher_request()
                    && let Some(o) = self.overlay.as_mut()
                    && let Some(exec) = o.on_telos_finisher_request(&mut self.scene)
                {
                    pt.on_telos_finisher_executed(&exec, Some(play));
                    self.sim_snap_dirty = true;
                }
                if pt.take_telos_speeder_interact_request()
                    && let Some(o) = self.overlay.as_mut()
                    && o.on_telos_speeder_interact(&mut self.scene)
                {
                    self.sim_snap_dirty = true;
                }
                if let Some(o) = self.overlay.as_mut() {
                    let speeder_acts = o.take_telos_speeder_combat_actions();
                    if !speeder_acts.is_empty() {
                        pt.on_telos_speeder_combat_actions(&speeder_acts, &mut self.scene, Some(play));
                        self.sim_snap_dirty = true;
                    }
                }
                let overrides = pt.active_combat_companions();
                if let Some(o) = self.overlay.as_mut() {
                    o.set_external_companions(&overrides);
                }
                let want_battle = pt.in_active_combat();
                if want_battle != self.playtest_battle_music {
                    self.playtest_battle_music = want_battle;
                    crate::sound_calls::push(crate::sound_calls::Call::Area(
                        crate::sound_calls::AreaCall::Battle(want_battle),
                    ));
                }
                let hide_vanilla_hud = pt.wants_combat_hud();
                let hide_vanilla_action_bar = pt.wants_hide_vanilla_action_bar();
                let active_good_buffs = if pt.is_live_enabled() { pt.active_good_buff_count() } else { 0 };
                let active_good_buffs_by_id = if pt.is_live_enabled() {
                    pt.active_good_buff_counts_by_sim_id()
                } else {
                    Vec::new()
                };
                let bark_req = pt.take_bark_request();
                let medpac_req = pt.take_medpac_use_request();
                let mine_req = pt.take_mine_use_request();
                let grenade_req = pt.take_grenade_use_request();
                let implant_req = pt.take_mandalore_implant_request();
                let shield_charge_reqs = pt.take_shield_charge_consume_requests();
                let break_stealth_req = pt.take_break_stealth_request();
                if let Some(o) = self.overlay.as_mut() {
                    o.set_hide_vanilla_hud(hide_vanilla_hud);
                    o.set_hide_vanilla_action_bar(hide_vanilla_action_bar);
                    o.set_redeemed_combat_engaged(pt.is_live_enabled() && want_battle);
                    o.set_redeemed_buff_count(active_good_buffs);
                    o.set_redeemed_buff_counts_by_id(&active_good_buffs_by_id);
                    if let Some((text, dur)) = bark_req {
                        o.show_bark(&text, dur);
                    }
                    if let Some(resref) = medpac_req
                        && o.use_medical_item(&resref)
                    {
                        self.sim_snap_dirty = true;
                    }
                    if let Some(resref) = mine_req
                        && o.use_mine_item(&resref)
                    {
                        self.sim_snap_dirty = true;
                    }
                    if let Some(resref) = grenade_req
                        && o.consume_grenade_item(&resref)
                    {
                        self.sim_snap_dirty = true;
                    }
                    if let Some(idx) = implant_req
                        && o.set_mandalore_implant(idx)
                    {
                        self.sim_snap_dirty = true;
                    }
                    for slot in shield_charge_reqs {
                        if o.consume_equipped_shield_charge(slot) {
                            self.sim_snap_dirty = true;
                        }
                    }
                    if break_stealth_req && o.break_pc_stealth() {
                        self.sim_snap_dirty = true;
                    }
                }
                let prompt = if !hide_vanilla_hud
                    || ui_capturing
                    || framed.captured
                    || menu_open
                    || self.overlay.as_ref().is_some_and(|o| o.loading_up())
                {
                    None
                } else {
                    self.overlay.as_deref().and_then(|o| o.nearest_interact_prompt(play))
                };
                pt.set_interact_prompt(prompt);
            }
            self.camera = match framed.camera {
                Some(c) => Camera { near: self.camera.near, far: self.camera.far, ..c },
                None => play.camera(&play_like(&self.camera, self.play_fov)),
            };
            if let Some(o) = self.overlay.as_mut() {
                o.sync_hud(&self.scene, &self.camera, self.play.as_ref());
            }
            if let Some(destination) = destination {
                if self.overlay.as_ref().is_some_and(|o| o.movies_pending()) {
                    println!("transition: to {} once the movies asked before it are over", destination.module);
                    self.pending_travel = Some(destination);
                } else {
                    self.go_to(&destination);
                }
            }
            return;
        }
        if let Some(pt) = self.playtest.as_mut() {
            pt.set_interact_prompt(None);
        }
        let speed = if shift { 20.0 } else { 5.0 };
        let (forward, right) = (self.camera.forward(), self.camera.right());
        let mut motion = glam::Vec3::ZERO;
        for (key, dir) in [
            (KeyCode::KeyW, forward),
            (KeyCode::KeyS, -forward),
            (KeyCode::KeyD, right),
            (KeyCode::KeyA, -right),
            (KeyCode::KeyE, glam::Vec3::Z),
            (KeyCode::KeyQ, -glam::Vec3::Z),
        ] {
            if self.keys.contains(&key) {
                motion += dir;
            }
        }
        self.camera.position += motion * speed * dt;
        if !paused {
            let t_scene = Instant::now();
            self.scene.client_frame(dt);
            let t = self.scene.time + dt;
            self.scene.set_view(self.camera.position, self.camera.orientation());
            self.scene.update(t);
            self.last_step_scene_ms = t_scene.elapsed().as_secs_f32() * 1000.0;
        }
    }
}

/// What the focus functions call, in the viewer: the server's pause state 2 is `focus_paused`; the
/// input needs no switch (winit sends none to a window without the focus); the gamma is the
/// brightness pass's, which keeps its value. The sound engine's focus requests ( 5 and 6
/// tsl-audio's `SoundSystem::pause_request`) are not reached from here: logged.
struct ViewerFocus<'a> {
    paused: &'a mut bool,
    gamma: f32,
}

impl crate::focus::Host for ViewerFocus<'_> {
    fn sound(&mut self) -> bool {
        false
    }
    fn sound_focus(&mut self, _code: u32, _arg: u32) {}
    fn server(&mut self) -> bool {
        true
    }
    fn get_pause_state(&mut self, _kind: u32) -> u32 {
        *self.paused as u32
    }
    fn set_pause_state(&mut self, _kind: u32, on: u32) {
        *self.paused = on != 0;
        println!("focus: the game {} (the server's pause state 2)", if on != 0 { "paused, the window in the background" } else { "goes on, the window in front" });
    }
    fn set_input_active(&mut self, on: u32, _b: u32) {
        println!("focus: input {}", if on != 0 { "on" } else { "off" });
    }
    fn gamma(&mut self) -> f32 {
        self.gamma
    }
    fn set_gamma(&mut self, _gamma: f32) {}
}

/// The right stick's tilt: degrees per frame at full deflection (the mouse's own unit is the viewer's).
const PAD_TILT_DEGREES: f32 = 1.5;

/// What the pad gives one frame of the viewer.
#[derive(Clone, Copy, Debug, Default)]
struct PadStep {
    /// The left stick as the keys' drive.
    drive: (f32, f32),
    /// The right stick's turn and tilt.
    look: (f32, f32),
    /// Left stick pushed less than all the way: walk (the keys' Shift).
    walk: bool,
}

/// Converts raw analog stick input into a clean 360-degree unit drive vector + radial walk gate.
/// Keeping `drive` unit-length prevents `CamRelative::control` from double-halving cardinal slow-walks
/// (which stalled below `1.0 m/s` or snapped 2x faster when crossing diagonal normalization) and fixes
/// full 45-degree diagonal stick pushes (`~0.707, ~0.707`) falsely triggering slow-walk.
fn pad_drive_step(frame: &crate::gamepad::PadFrame) -> PadStep {
    let lx = frame.left.0.clamp(-1.0, 1.0);
    let ly = frame.left.1.clamp(-1.0, 1.0);
    let mag = lx.hypot(ly);
    let (drive, walk) = if mag < crate::gamepad::DEAD_ZONE {
        ((0.0, 0.0), false)
    } else {
        ((lx / mag, ly / mag), mag < 0.75)
    };
    PadStep { drive, look: crate::gamepad::look_input(frame), walk }
}

impl Viewer {
    /// The controller once a frame: its sticks, and each pressed button as the key the game's menu key of that button
    /// is (gamepad::menu_events for the play class, then the key the viewer has for the event): A the default action
    /// (R), X the next party member (Tab), the shoulders the targets (Q, E), Start the pause (Space), the left stick's
    /// click the flourish (X), the right stick's click the free look (Caps Lock), Back the options (Esc, only when the
    /// overlay takes it). B, Y and the hat need the HUD's pad focus (gamepad_menu.rs HudFocus), which the viewer's HUD does
    /// not drive yet.
    /// Returns `true` when an active 1v1 solo ring bout (Unarmed Fighting Circuit cage match or
    /// Polar Plateau Vision) is underway, locking party switching so the player cannot swap out to
    /// an outside companion and strand the locked ring.
    fn is_solo_ring_bout_active(&self) -> bool {
        if let Some(server) = self.overlay.as_deref().and_then(|o| o.server()) {
            tsl_sim::phase_a::active_solo_ring_bout_in_server(server)
        } else {
            self.last_sim_snap
                .as_ref()
                .is_some_and(|s| s.solo_ring_bout || s.unarmed_ring_bout)
        }
    }

    fn poll_pad(&mut self) -> PadStep {
        self.poll_pad_dt(1.0 / 60.0)
    }

    fn poll_pad_dt(&mut self, dt: f32) -> PadStep {
        use crate::gamepad::{self, Class};
        let (class, in_dialog, ui_capturing) = self.overlay_input_state();
        let loading_wait = self.loading_waiting();
        let Some(pad) = self.pad.as_mut() else {
            if !ui_capturing
                && !loading_wait
                && let Some(pt) = self.playtest.as_mut()
            {
                pt.on_pad("", None, None, &mut self.scene, self.play.as_mut());
            }
            return PadStep::default();
        };
        let pad_name = pad.name();
        let pad_ids = pad.ids();
        let Some(frame) = pad.poll() else {
            self.pad_last = gamepad::PadFrame::default();
            self.pad_triggers_down = (false, false);
            if !ui_capturing
                && !loading_wait
                && let Some(pt) = self.playtest.as_mut()
            {
                pt.on_pad(&pad_name, pad_ids, None, &mut self.scene, self.play.as_mut());
            }
            return PadStep::default();
        };
        let records = gamepad::diff(&self.pad_last, &frame);
        // When the game is paused ("PAUSED - PRESS <PAUSE> TO CONTINUE") during live play,
        // pressing controller Back/View immediately resumes BOTH Classic & Redeemed combat (matching
        // Spacebar pause toggle), while Start remains free to open the original KOTOR II menu!
        if self.paused && !ui_capturing && !in_dialog && !loading_wait {
            let unpause_pressed = records.iter().any(|r| {
                r.value == 1 && r.control == 0x30 + gamepad::button::BACK
            });
            if unpause_pressed {
                self.paused = false;
                self.pad_last = frame;
                let (next_triggers, _) = step_triggers(self.pad_triggers_down, frame.triggers);
                self.pad_triggers_down = next_triggers;
                if let Some(pt) = self.playtest.as_mut() {
                    pt.sync_pad_frame_silent(&pad_name, pad_ids, &frame);
                }
                self.sim_snap_dirty = true;
                return PadStep::default();
            }
        }
        let consumed = if ui_capturing || loading_wait {
            false
        } else {
            self.playtest
                .as_mut()
                .is_some_and(|pt| pt.on_pad(&pad_name, pad_ids, Some(&frame), &mut self.scene, self.play.as_mut()))
        };
        if let Some(dir) = self.playtest.as_mut().and_then(|pt| pt.take_cycle_target_request())
            && !ui_capturing
            && !loading_wait
            && class == Class::Play
            && !self.is_freelook_active()
        {
            let cycled = if let (Some(o), Some(play)) = (self.overlay.as_mut(), self.play.as_mut()) {
                o.cycle_target_step(dir > 0, play)
            } else {
                false
            };
            if cycled {
                self.sim_snap_dirty = true;
            } else if let Some(o) = self.overlay.as_mut() {
                let key = if dir < 0 { KeyCode::KeyQ } else { KeyCode::KeyE };
                if o.key(key, true, &self.scene, self.play.as_mut()) {
                    o.key(key, false, &self.scene, self.play.as_mut());
                    self.sim_snap_dirty = true;
                }
            }
        }
        let eff_frame = self.playtest.as_ref().map_or(frame, |pt| pt.mask_pad_frame(&frame));
        let records = gamepad::diff(&self.pad_last, &eff_frame);
        let prev_pad = self.pad_last;
        self.pad_last = eff_frame;
        let (next_triggers, (lt_pressed, rt_pressed)) = step_triggers(self.pad_triggers_down, eff_frame.triggers);
        self.pad_triggers_down = next_triggers;
        if loading_wait {
            let confirmed = records.iter().any(|r| {
                r.value == 1
                    && (r.control == 0x30 + gamepad::button::A || r.control == 0x30 + gamepad::button::START)
            });
            if confirmed {
                self.confirm_loading_screen();
            }
            return PadStep::default();
        }
        if consumed {
            if self.playtest.as_ref().is_some_and(|pt| pt.captures_sticks()) {
                return PadStep::default();
            }
            if rt_pressed
                && class == Class::Play
                && !ui_capturing
                && !in_dialog
                && !self.is_freelook_active()
            {
                if self.is_solo_ring_bout_active() {
                    if let Some(o) = self.overlay.as_mut() {
                        o.show_bark("1V1 RING BOUT -- PARTY SWITCH LOCKED!", 1.5);
                    }
                } else if self.playtest.as_ref().is_some_and(|pt| pt.allow_pad_party_switch())
                    && let Some(o) = self.overlay.as_mut()
                {
                    o.switch_party(true);
                    if let Some(pt) = self.playtest.as_mut() {
                        pt.on_party_switched();
                    }
                    self.sim_snap_dirty = true;
                }
            }
            return pad_drive_step(&frame);
        }
        // Native gamepad modals (Ship-Selector Terminal, Custom Combo Builder) consume raw
        // `(prev_pad, eff_frame, dt)` directly BEFORE `Class::Gui` keyboard synthesis so START,
        // RS orbit, LT/RT zoom/speed, and Y/R3 work natively without turning START into Escape.
        if let Some(o) = self.overlay.as_mut()
            && o.pad_frame(&prev_pad, &eff_frame, dt)
        {
            return PadStep::default();
        }
        let mut pad_events = gamepad::menu_events(class, &records, false);
        // Let Left Stick edges also navigate menus, Level Up, Workbench, Lab Station, and dialogs
        // alongside the D-Pad so players using either stick or D-Pad never get stuck in a UI!
        if matches!(class, Class::Gui | Class::Dialog) {
            const STICK_THRESH: f32 = 0.62;
            if frame.left.0 <= -STICK_THRESH && prev_pad.left.0 > -STICK_THRESH && !pad_events.contains(&0x2f) {
                pad_events.push(0x2f);
            } else if frame.left.0 >= STICK_THRESH && prev_pad.left.0 < STICK_THRESH && !pad_events.contains(&0x30) {
                pad_events.push(0x30);
            }
            if frame.left.1 >= STICK_THRESH && prev_pad.left.1 < STICK_THRESH && !pad_events.contains(&0x31) {
                pad_events.push(0x31);
            } else if frame.left.1 <= -STICK_THRESH && prev_pad.left.1 > -STICK_THRESH && !pad_events.contains(&0x32) {
                pad_events.push(0x32);
            }
        }
        for event in pad_events {
            let key = match class {
                Class::Gui | Class::Dialog => match event {
                    0x27 => KeyCode::Enter,
                    0x28 | 0x2d | 0x2e => KeyCode::Escape,
                    0x29 => KeyCode::KeyX,
                    0x2a => KeyCode::Tab,
                    0x2f => KeyCode::ArrowLeft,
                    0x30 => KeyCode::ArrowRight,
                    0x31 => KeyCode::ArrowUp,
                    0x32 => KeyCode::ArrowDown,
                    0x35 => KeyCode::KeyQ,
                    0x36 => KeyCode::KeyE,
                    _ => continue,
                },
                Class::MiniGame => match event {
                    // 0xd9 (A / MGshoot) and 0x16 (B / fire) shoot; 0xfd (Start / PauseMinigame) pauses.
                    0xd9 | 0x16 => KeyCode::Space,
                    0xfd => KeyCode::Escape,
                    _ => continue,
                },
                _ => {
                    if self.is_freelook_active() {
                        match event {
                            1 | 0x28 => {
                                self.set_free_look(false);
                                continue;
                            }
                            0xe0 => {
                                self.set_free_look(false);
                                KeyCode::Escape
                            }
                            0xb => {
                                self.set_free_look(false);
                                KeyCode::Space
                            }
                            _ => continue,
                        }
                    } else {
                        if matches!(event, 0x27 | 0x28 | 0x2f | 0x30 | 0x31 | 0x32)
                            && self.overlay.as_mut().is_some_and(|o| o.pad_hud_event(event))
                        {
                            continue;
                        }
                        if matches!(event, 0x2f | 0x30 | 0x31 | 0x32)
                            && self
                                .playtest
                                .as_mut()
                                .is_some_and(|pt| pt.on_fallback_dpad(event, &mut self.scene, self.play.as_mut()))
                        {
                            continue;
                        }
                        // Prevent gamepad `A` (`0x27`) from falling through to vanilla `KeyCode::KeyR`
                        // (`DEFAULT_ACTION`) on a stale off-screen target when Redeemed Action Mode is live:
                        // only activate the live visible `[A]` interactable prompt right in front of the player!
                        if event == 0x27
                            && self.playtest.as_ref().is_some_and(|pt| pt.is_live_enabled())
                        {
                            if let (Some(o), Some(p)) = (self.overlay.as_mut(), self.play.as_ref())
                                && o.nearest_interact_prompt(p).is_some()
                            {
                                let _ = o.use_door_ahead(p);
                                self.sim_snap_dirty = true;
                            }
                            continue;
                        }
                        match event {
                            0x27 => KeyCode::KeyR,
                            0x28 => KeyCode::KeyF,
                            0x29 => {
                                if self.is_solo_ring_bout_active() {
                                    if let Some(o) = self.overlay.as_mut() {
                                        o.show_bark("1V1 RING BOUT -- PARTY SWITCH LOCKED!", 1.5);
                                    }
                                } else if let Some(o) = self.overlay.as_mut() {
                                    o.switch_party(true);
                                    if let Some(pt) = self.playtest.as_mut() {
                                        pt.on_party_switched();
                                    }
                                    self.sim_snap_dirty = true;
                                }
                                continue;
                            }
                            0x2a => KeyCode::KeyV,
                            0xcc | 0xcd => {
                                if let (Some(o), Some(play)) = (self.overlay.as_mut(), self.play.as_mut())
                                    && o.cycle_target_step(event == 0xcd, play)
                                {
                                    self.sim_snap_dirty = true;
                                    continue;
                                }
                                if event == 0xcc { KeyCode::KeyQ } else { KeyCode::KeyE }
                            }
                            // START opens the original KOTOR II Options/In-Game menu;
                            // BACK toggles Pause (like Spacebar), never Free Look.
                            0xe0 => KeyCode::Escape,
                            0xf2 => KeyCode::KeyX,
                            1 => {
                                self.toggle_free_look();
                                continue;
                            }
                            0xb => KeyCode::Space,
                            _ => continue,
                        }
                    }
                }
            };
            let handled_by_overlay = if let Some(o) = self.overlay.as_mut() {
                // Down and up, as one tap of the key.
                if o.key(key, true, &self.scene, self.play.as_mut()) {
                    o.key(key, false, &self.scene, self.play.as_mut());
                    if !ui_capturing {
                        self.sim_snap_dirty = true;
                    }
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if !handled_by_overlay && key == KeyCode::Space && class == Class::Play {
                self.paused = !self.paused;
            }
        }
        if matches!(class, Class::Play | Class::Gui) {
            if rt_pressed {
                if class == Class::Play && self.is_solo_ring_bout_active() {
                    if let Some(o) = self.overlay.as_mut() {
                        o.show_bark("1V1 RING BOUT -- PARTY SWITCH LOCKED!", 1.5);
                    }
                } else if let Some(o) = self.overlay.as_mut() {
                    o.switch_party(true);
                    if let Some(pt) = self.playtest.as_mut() {
                        pt.on_party_switched();
                    }
                    self.sim_snap_dirty = true;
                }
            }
            // In `Class::Play` (exploration & combat), ONLY `RT` changes party — `LT` is strictly
            // reserved for Guard / Perfect Parry (and `LT + A/X/Y` combos) and must NEVER trigger
            // an accidental party switch! Keep `LT` previous-character cycling strictly in `Class::Gui`.
            if class == Class::Gui
                && lt_pressed
                && let Some(o) = self.overlay.as_mut()
            {
                o.switch_party(false);
                if let Some(pt) = self.playtest.as_mut() {
                    pt.on_party_switched();
                }
                self.sim_snap_dirty = true;
            }
        } else if class == Class::MiniGame {
            if let Some(o) = self.overlay.as_mut() {
                let stick = if frame.left != (0.0, 0.0) { frame.left } else { frame.right };
                o.minigame_pad_stick(stick);
                if rt_pressed && o.key(KeyCode::Space, true, &self.scene, self.play.as_mut()) {
                    o.key(KeyCode::Space, false, &self.scene, self.play.as_mut());
                }
            }
        }
        if matches!(class, Class::Gui | Class::Dialog) {
            let (lx, ly) = frame.left;
            let nx = if lx > 0.55 {
                1
            } else if lx < -0.55 {
                -1
            } else if lx.abs() < 0.35 {
                0
            } else {
                self.pad_stick_dir.0
            };
            let ny = if ly > 0.55 {
                1
            } else if ly < -0.55 {
                -1
            } else if ly.abs() < 0.35 {
                0
            } else {
                self.pad_stick_dir.1
            };
            let prev = self.pad_stick_dir;
            self.pad_stick_dir = (nx, ny);
            let mut stick_keys = Vec::new();
            if nx != 0 && nx != prev.0 {
                stick_keys.push(if nx < 0 { KeyCode::ArrowLeft } else { KeyCode::ArrowRight });
            }
            if ny != 0 && ny != prev.1 {
                stick_keys.push(if ny > 0 { KeyCode::ArrowUp } else { KeyCode::ArrowDown });
            }
            for key in stick_keys {
                if let Some(o) = self.overlay.as_mut() {
                    if o.key(key, true, &self.scene, self.play.as_mut()) {
                        o.key(key, false, &self.scene, self.play.as_mut());
                    }
                }
            }
            return PadStep::default();
        } else {
            self.pad_stick_dir = (0, 0);
        }
        pad_drive_step(&frame)
    }

    /// What the overlay asked this frame: a slot loaded in place of the scene, or the game
    /// written into one (with the scene's picture taken first, without the GUI).
    fn requests(&mut self) {
        if let Some(o) = self.overlay.as_mut() {
            if let Some(cursor) = o.window_cursor() {
                self.cursor_pending = Some(cursor);
            }
            // CExoInput::SetMousePos (a minigame's frame): the cursor back at the middle of the window (not while the window is
            // in the background: the OS cursor is not the game's then).
            if let (Some((x, y)), Some(a)) = (o.cursor_warp(), &self.active)
                && a.window.has_focus()
            {
                let _ = a.window.set_cursor_position(winit::dpi::PhysicalPosition::new(f64::from(x), f64::from(y)));
            }
            if let Some(warp) = o.screen_cursor_warp() {
                self.warp_pending = Some(warp);
            }
            if let Some(r) = o.renderer_restart() {
                self.vsync = r.vsync;
                self.fps_limit = r.fps_limit;
                self.frame_pacer.set_limit(self.fps_limit);
                if let Some(a) = &mut self.active {
                    // ReInitAurora: the swap chain follows V-Sync + FPS limit at once.
                    let present_mode = select_present_mode(&a.supported_present_modes, self.vsync, self.fps_limit);
                    a.config.present_mode = present_mode;
                    if !self.minimized && !a.gpu.is_device_lost() {
                        a.surface.configure(&a.gpu.device, &a.config);
                    }
                    println!(
                        "window: fps limit -> {} (PresentMode::{present_mode:?}, v-sync {})",
                        fps_limit_log_label(self.fps_limit),
                        if r.vsync { "on" } else { "off" }
                    );
                }
            }
            if let Some(d) = o.display_change() {
                self.options.width = d.width;
                self.options.height = d.height;
                if let Some(a) = &self.active {
                    // : the window takes the mode's size (the surface follows the Resized event).
                    let _ = a.window.request_inner_size(winit::dpi::PhysicalSize::new(d.width, d.height));
                }
                println!("window: display {}x{} @ {} Hz", d.width, d.height, d.refresh);
            }
        }
        while let Some(request) = self.overlay.as_mut().and_then(|o| o.request()) {
            match request {
                Request::Load(dir) => self.load_slot(&dir),
                Request::Save(save) => self.save_now(save),
                Request::MainMenu => {
                    println!("window: the main menu was asked for (the game over's Main Menu): the game's window closes and its process ends with the main menu's exit code; the menu process that started it (gui.rs) shows the main menu again (a game started on its own just ends)");
                    self.leave_to_menu = true;
                    LEFT_TO_MENU.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
        }
        if let Some(req) = self.overlay.as_mut().and_then(|o| o.take_script_autosave()) {
            self.autosave_now(req);
        }
    }

    /// Writes `000001 - AUTOSAVE` (triggered by NWScript `DoSinglePlayerAutoSave`) without
    /// disturbing the session's loaded save directory.
    fn autosave_now(&mut self, request: SaveRequest) {
        if self.save_slot.is_none() || self.play.is_none() {
            return;
        }
        let t_total = Instant::now();
        let t_shot = Instant::now();
        let shot = if let Some(a) = self.active.as_mut() {
            let mut options = self.options.clone();
            options.width = a.config.width;
            options.height = a.config.height;
            a.gpu
                .render_rgba(&self.scene, &self.camera, &options, &mut |_, _, _, _| {})
                .map(|rgba| crate::snapshot::screen_tga(&rgba, options.width as usize, options.height as usize))
        } else {
            Ok(crate::snapshot::screen_tga(&vec![0u8; 64 * 64 * 4], 64, 64))
        };
        let screenshot_ms = t_shot.elapsed().as_secs_f32() * 1000.0;
        if let Some(o) = self.overlay.as_mut() {
            o.sync_before_save();
        }
        let server = self.overlay.as_ref().and_then(|o| o.server());
        let (Some(write), Some(play)) = (self.save_slot.as_mut(), self.play.as_ref()) else { return };
        self.save_in_progress = true;
        let result = shot.and_then(|tga| write(&request, play, server, tga));
        self.save_in_progress = false;
        let mut ev = crate::perf_telemetry::take_last_save_stage_timings().unwrap_or_default();
        ev.mode = "autosave".into();
        if ev.module.is_empty() {
            ev.module = self.scene.area_module.clone();
        }
        ev.ok = result.is_ok();
        ev.screenshot_ms = screenshot_ms;
        ev.total_ms = t_total.elapsed().as_secs_f32() * 1000.0;
        self.telemetry.record_save(ev);
        match &result {
            Ok(line) => println!("autosave: {line}"),
            Err(e) => eprintln!("autosave: {e}"),
        }
        if let Some(o) = self.overlay.as_mut() {
            o.autosaved(&result);
        }
    }

    fn load_slot(&mut self, dir: &std::path::Path) {
        let t_load_all = Instant::now();
        if self.load_save.is_none() {
            eprintln!("load: no way to load {} here (start with --save SAVEDIR --play)", dir.display());
            return;
        }
        // : ShowLoadScreen(1, 1, 0) for the module the slot is in, the bar at 0.
        let module = tsl_formats::save::Save::open(dir).ok().and_then(|s| s.info.map(|i| i.last_module.to_ascii_lowercase())).unwrap_or_default();
        if let Some(prep) = self.prepare_load_sound.as_mut() {
            prep();
        }
        if let Some(o) = self.overlay.as_mut() {
            o.loading(crate::overlay::Loading::Show { module: &module, saving: false });
            o.loading(crate::overlay::Loading::Bar(12));
        }
        self.present_loading_sync();
        let Some(load) = self.load_save.as_mut() else { return };
        let t_load_mod = Instant::now();
        let result = load(dir);
        let load_module_ms = t_load_mod.elapsed().as_secs_f32() * 1000.0;
        match result {
            Ok(mut loaded) => {
                let arrival = loaded.arrival;
                self.paused = false;
                self.world = None;
                self.scene = arrival.scene;
                self.options.clear = self.scene.lighting.fog_colour;
                self.camera.fov = arrival.fov;
                self.play_fov = arrival.fov;
                self.camera = arrival.play.camera(&self.camera);
                self.play = Some(arrival.play);
                self.title = arrival.title;
                if let Some(a) = &self.active {
                    loaded.overlay.resized((a.config.width, a.config.height));
                }
                // Keep the vanilla loading screen up seamlessly through GPU scene upload and
                // post-load wiring so the player watches the bar fill instead of a frozen frame.
                let wait_on_load = loaded.overlay.wait_on_load_screen();
                let loaded_fps_limit = loaded.overlay.fps_limit();
                loaded.overlay.loading(crate::overlay::Loading::Show { module: &module, saving: false });
                loaded.overlay.loading(crate::overlay::Loading::Bar(60));
                self.overlay = Some(loaded.overlay);
                if loaded_fps_limit != self.fps_limit {
                    self.fps_limit = loaded_fps_limit;
                    self.frame_pacer.set_limit(self.fps_limit);
                    if let Some(a) = &mut self.active {
                        let present_mode = select_present_mode(&a.supported_present_modes, self.vsync, self.fps_limit);
                        if a.config.present_mode != present_mode {
                            a.config.present_mode = present_mode;
                            if !self.minimized && !a.gpu.is_device_lost() {
                                a.surface.configure(&a.gpu.device, &a.config);
                            }
                        }
                    }
                }
                self.present_loading_sync();
                let mut pbr_mount_ms = 0.0f32;
                let mut gpu_load_ms = 0.0f32;
                if let Some(a) = &mut self.active {
                    let t_pbr = Instant::now();
                    crate::env_overhaul::apply_env_models_for_scene(&mut a.gpu, &self.scene, Some(&self.redeemed_models));
                    pbr_mount_ms = t_pbr.elapsed().as_secs_f32() * 1000.0;
                    let t_gpu = Instant::now();
                    a.gpu.load_scene(&self.scene);
                    gpu_load_ms = t_gpu.elapsed().as_secs_f32() * 1000.0;
                    a.window.set_title(&self.title);
                    let (mounted_pbr_templates, pbr_vram_mb) = a.gpu.mounted_pbr_summary();
                    let audit = a.gpu.audit_placeable_integrity(&self.scene, &module, "load_slot");
                    self.telemetry.record_asset_integrity(audit);
                    self.telemetry.record_area_load(crate::perf_telemetry::AreaLoadEvent {
                        module: module.clone(),
                        reason: "load_slot".into(),
                        load_ms: t_load_all.elapsed().as_secs_f32() * 1000.0,
                        load_module_ms,
                        pbr_mount_ms,
                        gpu_load_ms,
                        autosave_ms: 0.0,
                        instances: self.scene.instances.len(),
                        items: self.scene.items.len(),
                        lights: self.scene.lights.len(),
                        emitters: self.scene.emitters.len(),
                        mounted_pbr_templates,
                        pbr_vram_mb,
                        gpu_adapter: a.gpu.adapter_info.name.clone(),
                    });
                }
                let _ = (pbr_mount_ms, gpu_load_ms);
                if let Some(o) = self.overlay.as_mut() {
                    o.loading(crate::overlay::Loading::Bar(90));
                }
                self.present_loading_sync();
                // Switch area audio immediately so destination music plays continuously through
                // the final fade-in without resetting.
                if let Some(enter) = self.enter_sound.as_mut() {
                    enter(&module);
                }
                let live_enabled = self.playtest.as_ref().is_some_and(|pt| pt.is_live_enabled());
                if let Some(o) = self.overlay.as_mut() {
                    o.set_redeemed_combat_active(live_enabled, self.playtest.is_some());
                }
                if let (Some(pt), Some(p)) = (self.playtest.as_mut(), self.play.as_mut()) {
                    pt.on_module_loaded(&mut self.scene, p);
                }
                self.last_sim_snap = None;
                self.sim_snap_dirty = false;
                self.sim_snap_elapsed = 0.0;
                self.playtest_battle_music = false;
                self.sync_playtest_snapshot(true);
                if let Some(enabled) = self.overlay.as_mut().and_then(|o| o.take_redeemed_combat_toggle()) {
                    self.apply_live_combat_mode(enabled, true, false);
                }
                self.sync_overlay_hud_flags();
                if let Some(o) = self.overlay.as_mut() {
                    o.loading(crate::overlay::Loading::Bar(100));
                }
                self.present_loading_sync();
                // Clear held keys & mouse-look on every save load so a mouse button released during
                // the blocking load screen can never strand `self.looking = true` and block camera sticks.
                self.keys.clear();
                self.left_held = false;
                self.look_raw = false;
                self.mouse = Vec2::ZERO;
                self.update_look();
                if wait_on_load {
                    if let Some(o) = self.overlay.as_mut() {
                        o.loading(crate::overlay::Loading::Ready);
                    }
                    self.loading_click_down = false;
                    self.present_loading();
                } else if let Some(o) = self.overlay.as_mut() {
                    o.loading(crate::overlay::Loading::Hide);
                }
                self.last = Instant::now();
            }
            Err(e) => {
                if let Some(o) = self.overlay.as_mut() {
                    o.loading(crate::overlay::Loading::Hide);
                }
                eprintln!("load: {e}");
                if let Some(o) = self.overlay.as_mut() {
                    o.saved(&Err(e));
                }
            }
        }
    }

    /// The scene as Screen.tga (the camera's picture without the GUI, 256 x 256), then the game
    /// written through `save_slot`.
    fn save_now(&mut self, request: SaveRequest) {
        let t_total = Instant::now();
        let (Some(_), Some(_), Some(a)) = (self.save_slot.as_ref(), self.play.as_ref(), self.active.as_mut()) else {
            eprintln!("save: no way to save here (start with --save SAVEDIR --play)");
            return;
        };
        let mut options = self.options.clone();
        options.width = a.config.width;
        options.height = a.config.height;
        // The picture first (DoSaveGameScreenShot), then ShowLoadScreen(0, 1, 1) with
        // "Saving" and the bar from 0 to 100 (hint flag 0).
        let t_shot = Instant::now();
        let shot = a.gpu.render_rgba(&self.scene, &self.camera, &options, &mut |_, _, _, _| {}).map(|rgba| crate::snapshot::screen_tga(&rgba, options.width as usize, options.height as usize));
        let screenshot_ms = t_shot.elapsed().as_secs_f32() * 1000.0;
        if let Some(o) = self.overlay.as_mut() {
            o.loading(crate::overlay::Loading::Show { module: "", saving: true });
            o.loading(crate::overlay::Loading::Bar(crate::overlay::SAVE_BAR_START));
        }
        self.present_loading_sync();
        if let Some(o) = self.overlay.as_mut() {
            o.sync_before_save();
        }
        let server = self.overlay.as_ref().and_then(|o| o.server());
        let (Some(write), Some(play)) = (self.save_slot.as_mut(), self.play.as_ref()) else { return };
        self.save_in_progress = true;
        let result = shot.and_then(|tga| write(&request, play, server, tga));
        self.save_in_progress = false;
        let mut ev = crate::perf_telemetry::take_last_save_stage_timings().unwrap_or_default();
        ev.mode = if request.number == 0 { "quicksave".into() } else { "manual".into() };
        if ev.module.is_empty() {
            ev.module = self.scene.area_module.clone();
        }
        ev.ok = result.is_ok();
        ev.screenshot_ms = screenshot_ms;
        ev.total_ms = t_total.elapsed().as_secs_f32() * 1000.0;
        self.telemetry.record_save(ev);
        if let Some(o) = self.overlay.as_mut() {
            o.loading(crate::overlay::Loading::Bar(crate::overlay::SAVE_BAR_END));
        }
        self.present_loading_sync();
        match &result {
            Ok(line) => println!("{line}"),
            Err(e) => eprintln!("save: {e}"),
        }
        if let Some(o) = self.overlay.as_mut() {
            o.loading(crate::overlay::Loading::Hide);
            o.saved(&result);
        }
    }

    /// Polls for `.pr_hot_reload_request` every `0.5 s` (or `0.25 s` while retrying a transient
    /// unsavable moment). On a verified save into isolated slot `000099 - PR_HOTRELOAD`, deletes
    /// `.pr_hot_reload_request`, atomically writes `.pr_hot_reload_ready`, and returns `true` so
    /// the event loop exits cleanly (`0`).
    fn poll_hot_reload(&mut self) -> bool {
        if self.hot_reload_exit {
            return true;
        }
        let interval = if self.hot_reload_first_seen.is_some() {
            crate::hot_reload::RETRY_INTERVAL
        } else {
            crate::hot_reload::POLL_INTERVAL
        };
        if self.hot_reload_last_poll.elapsed() < interval {
            return false;
        }
        self.hot_reload_last_poll = Instant::now();

        let Some(req_path) = crate::hot_reload::find_request() else {
            self.hot_reload_first_seen = None;
            return false;
        };
        let sentinel_dir = req_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(|| std::path::PathBuf::from("."));

        // Permanent unsavable session (e.g. walkmesh-only viewer without --scripts or save_slot).
        if self.hot_reload_ctx.is_none()
            || self.save_slot.is_none()
            || self.play.is_none()
            || self.overlay.is_none()
        {
            let reason = "active session has no saveable gameplay state";
            eprintln!("hot-reload: deferred ({reason})");
            let payload = crate::hot_reload::ReadyPayload::Deferred { reason: reason.to_string() };
            crate::hot_reload::remove_request(&req_path);
            let _ = crate::hot_reload::write_ready(&sentinel_dir, &payload);
            self.hot_reload_first_seen = None;
            return false;
        }

        let first_seen = *self.hot_reload_first_seen.get_or_insert_with(Instant::now);

        let transient_block = hot_reload_viewer_defer_reason(
            self.save_in_progress,
            self.takeover.is_some(),
            self.arcade.is_active(),
            self.pending_travel.is_some(),
            self.loading_waiting() || self.overlay.as_deref().is_some_and(|o| o.loading_up()),
            self.overlay.as_deref().is_some_and(|o| o.movies_pending()),
            self.playtest.as_deref().is_some_and(|pt| pt.wants_ui_capture()),
            self.leave_to_menu,
        );

        if let Some(reason) = transient_block {
            if first_seen.elapsed() >= crate::hot_reload::RETRY_TIMEOUT {
                eprintln!("hot-reload: deferred after retry timeout ({reason})");
                let payload = crate::hot_reload::ReadyPayload::Deferred { reason: reason.to_string() };
                crate::hot_reload::remove_request(&req_path);
                let _ = crate::hot_reload::write_ready(&sentinel_dir, &payload);
                self.hot_reload_first_seen = None;
            }
            return false;
        }

        // Drain pending Redeemed consumable/mine/grenade/implant requests AND combat outcomes
        // (kills, boss surrenders, KO aborts, live vitals, enemy HP, Force Wheel globals) into
        // `tsl-sim` BEFORE `hot_reload_save_request()` and `sync_before_save()` so `about_to_wait`
        // hot-reloads never drop pending items or kills (and any triggered surrender dialogue is
        // caught by `hot_reload_save_request`).
        self.flush_playtest_before_hot_reload();

        let request = match self.overlay.as_mut().expect("overlay checked").hot_reload_save_request() {
            Ok(req) => req,
            Err(reason) => {
                if first_seen.elapsed() >= crate::hot_reload::RETRY_TIMEOUT {
                    eprintln!("hot-reload: deferred after retry timeout ({reason})");
                    let payload = crate::hot_reload::ReadyPayload::Deferred { reason: reason.to_string() };
                    crate::hot_reload::remove_request(&req_path);
                    let _ = crate::hot_reload::write_ready(&sentinel_dir, &payload);
                    self.hot_reload_first_seen = None;
                }
                return false;
            }
        };

        let ctx = self.hot_reload_ctx.as_ref().expect("hot_reload_ctx checked").clone();
        let save_dir = ctx.saves_dir.join(&request.folder);

        let t_total = Instant::now();
        let t_shot = Instant::now();
        let shot = if let Some(a) = self.active.as_mut()
            && !self.minimized
            && !a.gpu.is_device_lost()
            && a.config.width > 0
            && a.config.height > 0
        {
            let mut options = self.options.clone();
            options.width = a.config.width;
            options.height = a.config.height;
            a.gpu
                .render_rgba(&self.scene, &self.camera, &options, &mut |_, _, _, _| {})
                .map(|rgba| crate::snapshot::screen_tga(&rgba, options.width as usize, options.height as usize))
        } else {
            Ok(crate::snapshot::screen_tga(&vec![0u8; 64 * 64 * 4], 64, 64))
        };
        let screenshot_ms = t_shot.elapsed().as_secs_f32() * 1000.0;

        let show_bar = !self.minimized && self.active.is_some();
        if show_bar {
            if let Some(o) = self.overlay.as_mut() {
                o.loading(crate::overlay::Loading::Show { module: "", saving: true });
                o.loading(crate::overlay::Loading::Bar(crate::overlay::SAVE_BAR_START));
            }
            self.present_loading_sync();
        }
        if let Some(o) = self.overlay.as_mut() {
            o.sync_before_save();
        }

        let server = self.overlay.as_ref().and_then(|o| o.server());
        self.save_in_progress = true;
        let write_result = match (self.save_slot.as_mut(), self.play.as_ref()) {
            (Some(write), Some(play)) => shot.and_then(|tga| write(&request, play, server, tga)),
            _ => Err("save slot unavailable".to_string()),
        };
        self.save_in_progress = false;

        let verified = write_result.and_then(|line| {
            crate::hot_reload::verify_saved_slot(&save_dir)?;
            Ok(line)
        });

        let mut ev = crate::perf_telemetry::take_last_save_stage_timings().unwrap_or_default();
        ev.mode = "hot_reload".into();
        if ev.module.is_empty() {
            ev.module = self.scene.area_module.clone();
        }
        ev.ok = verified.is_ok();
        ev.screenshot_ms = screenshot_ms;
        ev.total_ms = t_total.elapsed().as_secs_f32() * 1000.0;
        self.telemetry.record_save(ev);

        match verified {
            Ok(line) => {
                if show_bar {
                    if let Some(o) = self.overlay.as_mut() {
                        o.loading(crate::overlay::Loading::Bar(crate::overlay::SAVE_BAR_END));
                    }
                    self.present_loading_sync();
                }
                println!("hot-reload: {line}");
                crate::texture_upgrade::flush_disk_cache_writes();
                let window_size = self
                    .active
                    .as_ref()
                    .filter(|a| !self.minimized && a.config.width > 0 && a.config.height > 0)
                    .map_or((self.options.width, self.options.height), |a| (a.config.width, a.config.height));
                let redeemed_live = self.playtest.as_ref().map(|pt| pt.is_live_enabled());
                let payload = ctx.build_save_payload(&save_dir, window_size, redeemed_live);
                crate::hot_reload::remove_request(&req_path);
                if let Err(e) = crate::hot_reload::write_ready(&sentinel_dir, &payload) {
                    eprintln!("hot-reload: failed to write ready receipt: {e}");
                    if show_bar && let Some(o) = self.overlay.as_mut() {
                        o.loading(crate::overlay::Loading::Hide);
                    }
                    self.hot_reload_first_seen = None;
                    return false;
                }
                self.telemetry.flush_and_shutdown();
                self.hot_reload_first_seen = None;
                self.hot_reload_exit = true;
                true
            }
            Err(err) => {
                eprintln!("hot-reload: save attempt failed: {err}");
                if show_bar && let Some(o) = self.overlay.as_mut() {
                    o.loading(crate::overlay::Loading::Hide);
                }
                if first_seen.elapsed() >= crate::hot_reload::RETRY_TIMEOUT {
                    let payload = crate::hot_reload::ReadyPayload::Deferred {
                        reason: format!("save failed: {err}"),
                    };
                    crate::hot_reload::remove_request(&req_path);
                    let _ = crate::hot_reload::write_ready(&sentinel_dir, &payload);
                    self.hot_reload_first_seen = None;
                }
                false
            }
        }
    }

    /// Flushes all pending Redeemed playtest item/mine/kill/surrender/vitals/Force-Wheel state into
    /// `self.overlay` right before a hot-reload snapshot so `about_to_wait` saves never drop events.
    fn flush_playtest_before_hot_reload(&mut self) {
        self.drain_playtest_requests();
        if let (Some(pt), Some(o)) = (self.playtest.as_mut(), self.overlay.as_mut()) {
            let polar_ko = pt.take_polar_vision_ko_request();
            let ring_ko = pt.take_unarmed_ring_ko_request();
            let surrenders = pt.take_sim_surrenders();
            let kills = pt.take_sim_kills();
            if polar_ko {
                let _ = o.abort_polar_vision_ko(&mut self.scene, self.play.as_mut());
            }
            if ring_ko {
                let _ = o.abort_unarmed_ring_ko(&mut self.scene, self.play.as_mut());
            }
            for surr_id in surrenders {
                o.trigger_sim_boss_surrender(surr_id, &mut self.scene);
            }
            for killed_id in kills {
                o.kill_sim_creature(killed_id, &mut self.scene);
            }
            if pt.is_live_enabled() {
                if let Some((sim_id, hp, fp)) = pt.take_sim_vitals_sync() {
                    o.sync_pc_vitals(sim_id, hp, fp);
                    sync_snap_vitals_from_server(self.last_sim_snap.as_mut(), o.server(), sim_id);
                }
                for (eid, ehp) in pt.take_sim_enemy_hp_sync() {
                    o.sync_enemy_hp(eid, ehp);
                }
            }
            o.sync_force_wheel_globals(false, pt.as_mut());
        }
    }

    fn init_gpu(&mut self, window: Arc<Window>) -> Result<(), String> {
        let t_init = Instant::now();
        self.instance = crate::gpu::preferred_wgpu_instance();
        let surface = self.instance.create_surface(window.clone()).map_err(|e| e.to_string())?;
        let mut gpu = pollster::block_on(Gpu::new(&self.instance, Some(&surface), self.options.samples))?;
        println!("GPU: {} ({:?})", gpu.adapter_info.name, gpu.adapter_info.backend);
        self.options.glow = gpu.initialize_frame_buffer_modifications(self.options.glow);
        let t_pbr = Instant::now();
        crate::env_overhaul::apply_env_models_for_scene(&mut gpu, &self.scene, Some(&self.redeemed_models));
        let pbr_mount_ms = t_pbr.elapsed().as_secs_f32() * 1000.0;
        let t_gpu = Instant::now();
        gpu.load_scene(&self.scene);
        let gpu_load_ms = t_gpu.elapsed().as_secs_f32() * 1000.0;
        let module = self.scene.area_module.clone();
        let (mounted_pbr_templates, pbr_vram_mb) = gpu.mounted_pbr_summary();
        let audit = gpu.audit_placeable_integrity(&self.scene, &module, "init_gpu");
        self.telemetry.record_asset_integrity(audit);
        self.telemetry.record_area_load(crate::perf_telemetry::AreaLoadEvent {
            module,
            reason: "init_gpu".into(),
            load_ms: t_init.elapsed().as_secs_f32() * 1000.0,
            load_module_ms: 0.0,
            pbr_mount_ms,
            gpu_load_ms,
            autosave_ms: 0.0,
            instances: self.scene.instances.len(),
            items: self.scene.items.len(),
            lights: self.scene.lights.len(),
            emitters: self.scene.emitters.len(),
            mounted_pbr_templates,
            pbr_vram_mb,
            gpu_adapter: gpu.adapter_info.name.clone(),
        });
        let size = window.inner_size();
        self.minimized = size.width == 0 || size.height == 0;
        if let Some(o) = self.overlay.as_deref() {
            self.fps_limit = o.fps_limit();
        }
        let format = crate::gpu::choose_surface_format(&surface, &gpu.adapter);
        let supported_present_modes = surface.get_capabilities(&gpu.adapter).present_modes;
        let present_mode = select_present_mode(&supported_present_modes, self.vsync, self.fps_limit);
        self.frame_pacer.set_limit(self.fps_limit);
        println!(
            "window: fps limit -> {} (PresentMode::{present_mode:?})",
            fps_limit_log_label(self.fps_limit)
        );
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        if !self.minimized {
            surface.configure(&gpu.device, &config);
            gpu.prewarm_targets(config.width, config.height, config.format);
            if let Some(o) = self.overlay.as_mut() {
                o.resized((config.width, config.height));
                o.prewarm_renderer(&gpu.device, &gpu.queue, config.format, (config.width, config.height));
            }
            if let Some(pt) = self.playtest.as_mut() {
                pt.prewarm_renderer(&gpu.device, &gpu.queue, config.format);
            }
            gpu.flush_prewarm();
        }
        self.active = Some(Active { window, surface, config, supported_present_modes, gpu });
        self.gpu_retry_at = None;
        Ok(())
    }

    /// Detects GPU device loss (e.g., live graphics driver update / TDR reset) and recreates the
    /// wgpu Instance, Surface, and Gpu in place so gameplay continues without crashing.
    fn ensure_gpu(&mut self) -> bool {
        if self.active.as_ref().is_some_and(|a| a.gpu.is_device_lost()) {
            eprintln!("gpu: device lost (driver update or reset); recreating renderer...");
            self.active = None;
            self.gpu_retry_at = Some(Instant::now());
        }
        if self.active.is_none()
            && let Some(window) = self.window.clone()
        {
            if self.gpu_retry_at.is_some_and(|t| Instant::now() < t) {
                return false;
            }
            match self.init_gpu(window) {
                Ok(()) => {
                    println!("gpu: renderer recreated cleanly");
                    self.last = Instant::now();
                }
                Err(e) => {
                    eprintln!("gpu: recovery pending: {e}");
                    self.gpu_retry_at = Some(Instant::now() + std::time::Duration::from_millis(250));
                    return false;
                }
            }
        }
        self.active.is_some() && !self.minimized
    }

    fn acquire_frame(a: &mut Active, minimized: bool) -> Option<wgpu::SurfaceTexture> {
        if minimized || a.gpu.is_device_lost() {
            return None;
        }
        match a.surface.get_current_texture() {
            Ok(f) => Some(f),
            Err(wgpu::SurfaceError::Outdated) => {
                let size = a.window.inner_size();
                if size.width > 0 && size.height > 0 {
                    a.config.width = size.width;
                    a.config.height = size.height;
                    a.surface.configure(&a.gpu.device, &a.config);
                }
                None
            }
            Err(wgpu::SurfaceError::Timeout) => None,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::OutOfMemory | wgpu::SurfaceError::Other) => {
                a.gpu.mark_device_lost();
                None
            }
        }
    }

    /// A transition going: the destination module loaded (`load_module`) in place of this one.
    /// One frame of the loading screen: the overlay alone over black (UpdateScreen's frame
    /// between the load's stages).
    fn present_loading(&mut self) {
        if !self.ensure_gpu() {
            return;
        }
        let minimized = self.minimized;
        let (Some(o), Some(a)) = (self.overlay.as_mut(), self.active.as_mut()) else { return };
        if !o.loading_up() {
            return;
        }
        let Some(frame) = Self::acquire_frame(a, minimized) else { return };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = a.gpu.device.create_command_encoder(&Default::default());
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("loading screen clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        }));
        a.gpu.queue.submit([encoder.finish()]);
        o.draw(&a.gpu.device, &a.gpu.queue, &view, a.config.format, (a.config.width, a.config.height), 1.0);
        frame.present();
    }

    /// Presents the vanilla loading screen synchronously across swapchain buffers and flushes the
    /// GPU queue so DWM displays the updated progress bar immediately before blocking CPU/disk load.
    fn present_loading_sync(&mut self) {
        for _ in 0..2 {
            self.present_loading();
        }
        if let Some(a) = self.active.as_ref() {
            let _ = a.gpu.device.poll(wgpu::PollType::Wait);
        }
    }

    fn go_to(&mut self, destination: &tsl_sim::transition::Destination) {
        let t_go_all = Instant::now();
        self.pending_travel = None;
        self.arcade_black_handoff = 0;
        if self.load_module.is_none() || self.play.is_none() {
            return;
        }
        // ShowLoadScreen, and LoadModule's bar (steps 0 + 1) before the module's load.
        if let Some(prep) = self.prepare_load_sound.as_mut() {
            prep();
        }
        if let Some(o) = self.overlay.as_mut() {
            o.loading(crate::overlay::Loading::Show { module: &destination.module, saving: false });
            o.loading(crate::overlay::Loading::Bar(15));
        }
        self.present_loading_sync();
        let (Some(load), Some(play)) = (self.load_module.as_mut(), self.play.as_ref()) else { return };
        let t_load_mod = Instant::now();
        let result = load(destination, play);
        let load_module_ms = t_load_mod.elapsed().as_secs_f32() * 1000.0;
        if let Some(o) = self.overlay.as_mut() {
            o.loading(crate::overlay::Loading::Bar(55));
        }
        self.present_loading_sync();
        let mut arrived = false;
        match result {
            Ok(arrival) => {
                arrived = true;
                // The world ran the module left behind.
                self.world = None;
                self.scene = arrival.scene;
                self.options.clear = self.scene.lighting.fog_colour;
                self.camera.fov = arrival.fov;
                self.play_fov = arrival.fov;
                self.camera = arrival.play.camera(&self.camera);
                self.play = Some(arrival.play);
                self.title = arrival.title;
                if let (Some(o), Some(p)) = (self.overlay.as_mut(), self.play.as_ref()) {
                    o.set_fov(arrival.fov);
                    o.travelled_at(&destination.module, &destination.tag, &self.scene, p);
                }
                if let Some(o) = self.overlay.as_mut() {
                    o.finish_load(&mut self.scene, self.play.as_mut());
                    o.loading(crate::overlay::Loading::Bar(78));
                }
                self.present_loading_sync();
                if let Some(p) = self.play.as_ref() {
                    self.camera = p.camera(&self.camera);
                }
                if let (Some(pt), Some(p)) = (self.playtest.as_mut(), self.play.as_mut()) {
                    pt.on_module_loaded(&mut self.scene, p);
                }
                self.last_sim_snap = None;
                self.sim_snap_dirty = false;
                self.sim_snap_elapsed = 0.0;
                self.playtest_battle_music = false;
                self.sync_playtest_snapshot(true);
                if let Some(enabled) = self.overlay.as_mut().and_then(|o| o.take_redeemed_combat_toggle()) {
                    self.apply_live_combat_mode(enabled, true, false);
                }
                self.sync_overlay_hud_flags();
                self.ensure_gpu();
                let mut pbr_mount_ms = 0.0f32;
                let mut gpu_load_ms = 0.0f32;
                let mut mounted_pbr_templates = 0usize;
                let mut pbr_vram_mb = 0.0f32;
                let mut gpu_adapter = String::new();
                if let Some(a) = &mut self.active {
                    let t_pbr = Instant::now();
                    crate::env_overhaul::apply_env_models_for_scene(&mut a.gpu, &self.scene, Some(&self.redeemed_models));
                    pbr_mount_ms = t_pbr.elapsed().as_secs_f32() * 1000.0;
                    let t_gpu = Instant::now();
                    a.gpu.load_scene(&self.scene);
                    gpu_load_ms = t_gpu.elapsed().as_secs_f32() * 1000.0;
                    a.window.set_title(&self.title);
                    let summary = a.gpu.mounted_pbr_summary();
                    mounted_pbr_templates = summary.0;
                    pbr_vram_mb = summary.1;
                    gpu_adapter = a.gpu.adapter_info.name.clone();
                    let audit = a.gpu.audit_placeable_integrity(&self.scene, &destination.module, "travel");
                    self.telemetry.record_asset_integrity(audit);
                }
                if let Some(o) = self.overlay.as_mut() {
                    o.loading(crate::overlay::Loading::Bar(95));
                }
                self.present_loading_sync();
                // Automatic transition autosave (`000001 - AUTOSAVE`, slot 1) while the loading
                // screen is up and the destination scene is populated.
                let mut autosave_ms = 0.0f32;
                if self.save_slot.is_some()
                    && let Some(req) = self.overlay.as_mut().and_then(|o| o.autosave_request(&destination.module))
                {
                    let t_auto = Instant::now();
                    let t_shot = Instant::now();
                    let shot = if let Some(a) = self.active.as_mut() {
                        let mut options = self.options.clone();
                        options.width = a.config.width;
                        options.height = a.config.height;
                        a.gpu
                            .render_rgba(&self.scene, &self.camera, &options, &mut |_, _, _, _| {})
                            .map(|rgba| crate::snapshot::screen_tga(&rgba, options.width as usize, options.height as usize))
                    } else {
                        Ok(crate::snapshot::screen_tga(&vec![0u8; 64 * 64 * 4], 64, 64))
                    };
                    let screenshot_ms = t_shot.elapsed().as_secs_f32() * 1000.0;
                    if let Some(o) = self.overlay.as_mut() {
                        o.sync_before_save();
                    }
                    let server = self.overlay.as_ref().and_then(|o| o.server());
                    if let (Some(write), Some(play)) = (self.save_slot.as_mut(), self.play.as_ref()) {
                        self.save_in_progress = true;
                        let res = shot.and_then(|tga| write(&req, play, server, tga));
                        self.save_in_progress = false;
                        autosave_ms = t_auto.elapsed().as_secs_f32() * 1000.0;
                        let mut ev = crate::perf_telemetry::take_last_save_stage_timings().unwrap_or_default();
                        ev.mode = "transition_autosave".into();
                        if ev.module.is_empty() {
                            ev.module = destination.module.clone();
                        }
                        ev.ok = res.is_ok();
                        ev.screenshot_ms = screenshot_ms;
                        ev.total_ms = autosave_ms;
                        self.telemetry.record_save(ev);
                        match &res {
                            Ok(line) => println!("autosave: {line}"),
                            Err(e) => eprintln!("autosave: {e}"),
                        }
                        if let Some(o) = self.overlay.as_mut() {
                            o.autosaved(&res);
                        }
                    }
                }
                self.telemetry.record_area_load(crate::perf_telemetry::AreaLoadEvent {
                    module: destination.module.clone(),
                    reason: "travel".into(),
                    load_ms: t_go_all.elapsed().as_secs_f32() * 1000.0,
                    load_module_ms,
                    pbr_mount_ms,
                    gpu_load_ms,
                    autosave_ms,
                    instances: self.scene.instances.len(),
                    items: self.scene.items.len(),
                    lights: self.scene.lights.len(),
                    emitters: self.scene.emitters.len(),
                    mounted_pbr_templates,
                    pbr_vram_mb,
                    gpu_adapter,
                });
                if let Some(o) = self.overlay.as_mut() {
                    o.loading(crate::overlay::Loading::Bar(100));
                }
                self.present_loading_sync();
            }
            Err(e) => eprintln!("transition to {}: {e}", destination.module),
        }
        if arrived
            && let Some(enter) = self.enter_sound.as_mut()
        {
            enter(&destination.module);
        }
        // Always drop held keys & mouse-look across module transitions (e.g. entering Fuel Depot
        // `103per` while holding RMB / LMB+RMB) so `self.looking` can never get stuck `true` and
        // starve right-stick camera rotation in `StickCamera::turn`.
        self.keys.clear();
        self.left_held = false;
        self.look_raw = false;
        self.mouse = Vec2::ZERO;
        self.update_look();
        if arrived && self.overlay.as_deref().is_some_and(|o| o.wait_on_load_screen()) {
            self.loading_click_down = false;
            if let Some(o) = self.overlay.as_mut() {
                o.loading(crate::overlay::Loading::Ready);
            }
            self.present_loading();
            self.last = Instant::now();
        } else {
            if let Some(o) = self.overlay.as_mut() {
                o.loading(crate::overlay::Loading::Hide);
            }
            self.last = Instant::now();
        }
    }

    /// Dispatches a non-takeover mouse button event, enforcing both the `ui_capturing` gate (so
    /// clicks in `Class::Dialog` / `Class::Gui` never leak into `PlaytestHook::on_mouse_button`)
    /// and the vanilla exploration gate (when `wants_combat_hud() == false` and `!pt_modal`, LMB
    /// goes to `overlay.mouse_button` first and RMB stays pure original KOTOR II mouse look).
    fn handle_mouse_button(&mut self, button: MouseButton, pressed: bool) {
        if self.arcade.is_active() {
            let _ = self.arcade.on_mouse_button_kind(button, pressed);
            self.flush_arcade_completion();
            return;
        }
        let (_, _, ui_capturing) = self.overlay_input_state();
        let pt_modal = self.playtest.as_ref().is_some_and(|pt| pt.menu_open() || pt.captures_sticks());
        let action_mouse = self.playtest.as_ref().is_some_and(|pt| pt.wants_action_mouse());
        let bar_clicks = self.playtest.as_ref().is_some_and(|pt| pt.handles_action_bar_click());
        match button {
            MouseButton::Right => {
                if !ui_capturing && (action_mouse || pt_modal || self.overlay.is_none()) {
                    let consumed = self.playtest.as_mut().is_some_and(|pt| {
                        pt.on_mouse_button(MouseButton::Right, pressed, self.looking, &mut self.scene, self.play.as_mut())
                    });
                    if consumed {
                        self.look_raw = false;
                        self.update_look();
                        return;
                    }
                }
                // Right mouse look active while held (only when not captured by a modal menu/dialog).
                self.look_raw = pressed && !ui_capturing;
                self.update_look();
                if let Some(o) = self.overlay.as_mut() {
                    o.right_button(pressed);
                }
            }
            MouseButton::Middle => {
                if !ui_capturing
                    && (action_mouse || pt_modal || self.overlay.is_none())
                    && let Some(pt) = self.playtest.as_mut()
                {
                    pt.on_mouse_button(MouseButton::Middle, pressed, self.looking, &mut self.scene, self.play.as_mut());
                }
            }
            MouseButton::Left => {
                if !ui_capturing && pt_modal {
                    if let Some(pt) = self.playtest.as_mut() {
                        pt.on_mouse_button(MouseButton::Left, pressed, self.looking, &mut self.scene, self.play.as_mut());
                    }
                    self.left_held = false;
                    return;
                }
                if !ui_capturing
                    && bar_clicks
                    && self.playtest.as_mut().is_some_and(|pt| {
                        pt.on_action_bar_mouse_button(MouseButton::Left, pressed, self.looking, &mut self.scene, self.play.as_mut())
                    })
                {
                    self.left_held = false;
                    self.sim_snap_dirty = true;
                    return;
                }
                // Track left button held state before forwarding to overlay / combat hook.
                self.left_held = pressed && !ui_capturing;
                let taken = self.overlay.as_mut().is_some_and(|o| o.mouse_button(pressed, &self.scene, &self.camera, self.play.as_mut()));
                if taken && !ui_capturing {
                    // Refresh `SimPartySnapshot` on the next frame so clicking Attack on a hostile
                    // via the vanilla target reticle or action bar turns combat mode on immediately.
                    self.sim_snap_dirty = true;
                }
                if !ui_capturing
                    && !taken
                    && (action_mouse || self.overlay.is_none())
                    && let Some(pt) = self.playtest.as_mut()
                {
                    pt.on_mouse_button(MouseButton::Left, pressed, self.looking, &mut self.scene, self.play.as_mut());
                    self.sim_snap_dirty = true;
                }
            }
            _ => {}
        }
    }

    /// Dispatches a non-takeover keyboard event, enforcing the `ui_capturing` gate so
    /// key-up, `Shift`, `KeyP`, etc. in `Class::Dialog` / `Class::Gui` never leak into `PlaytestHook::on_key`.
    /// Returns `true` when Escape requested exiting the viewer.
    fn handle_key(&mut self, code: KeyCode, pressed: bool, repeat: bool, text: Option<&str>) -> bool {
        if self.arcade.is_active() {
            if !(pressed && repeat) {
                let _ = self.arcade.on_key(code, pressed);
                self.flush_arcade_completion();
            }
            return false;
        }
        let (_, _, ui_capturing) = self.overlay_input_state();
        if matches!(code, KeyCode::ControlLeft | KeyCode::ControlRight) && !repeat {
            // Ctrl (keymap.2da's LookAbout, 0xdb / 0xdc): toggles mouse look as the right button does.
            self.look_raw = pressed && !ui_capturing;
            self.update_look();
        }
        // The overlay first: a conversation's keys, E on a creature, Tab's target.
        if repeat && ui_capturing {
            return false;
        }
        // Safety recovery: whenever Free Camera (`play.driving == false`) is active during gameplay,
        // `Esc`, `F1`, or `F8` always return cleanly to Play Camera regardless of whether Redeemed
        // or Classic mode is active (eliminates any cross-mode free-cam softlock).
        if pressed
            && !repeat
            && !ui_capturing
            && matches!(code, KeyCode::Escape | KeyCode::F1 | KeyCode::F8)
            && self.play.as_ref().is_some_and(|p| !p.driving)
            && !self.playtest.as_ref().is_some_and(|pt| pt.menu_open())
        {
            if let Some(p) = self.play.as_mut() {
                p.driving = true;
            }
            println!("playing (exited free camera)");
            if let Some(o) = self.overlay.as_mut() {
                o.show_bark("PLAY CAMERA", 2.0);
            }
            return false;
        }
        if pressed && !repeat && code == KeyCode::Escape && !ui_capturing && self.is_freelook_active() {
            self.set_free_look(false);
            return false;
        }
        // Block `Tab` party switching during an active 1v1 solo ring bout so the player cannot
        // swap onto an outside companion and strand the locked fighting cage.
        if !repeat
            && pressed
            && !ui_capturing
            && code == KeyCode::Tab
            && !self.playtest.as_ref().is_some_and(|pt| pt.menu_open())
            && self.is_solo_ring_bout_active()
        {
            if let Some(o) = self.overlay.as_mut() {
                o.show_bark("1V1 RING BOUT -- PARTY SWITCH LOCKED!", 1.5);
            }
            return false;
        }
        if !repeat
            && let Some(o) = self.overlay.as_mut()
            && (ui_capturing || !self.playtest.as_ref().is_some_and(|pt| pt.menu_open()))
            && o.key(code, pressed, &self.scene, self.play.as_mut())
        {
            if !pressed {
                self.keys.remove(&code);
            } else if !ui_capturing {
                // Refresh `SimPartySnapshot` on the next frame so pressing `R` / `1..3` on a
                // hostile target or `Tab` / `H` syncs combat state, active PC, and weapons immediately.
                self.sim_snap_dirty = true;
            }
            // Characters for an edit box (the save game's name).
            if pressed
                && let Some(text) = text
                && !text.chars().any(char::is_control)
                && let Some(o) = self.overlay.as_mut()
            {
                o.text(text);
            }
            return false;
        }
        let shift = self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight);
        let alt = self.keys.contains(&KeyCode::AltLeft) || self.keys.contains(&KeyCode::AltRight);
        // Live Action <-> Classic combat mode toggle (`F7`, debounced 0.35 s, blocked during modal GUI/dialog).
        if code == KeyCode::F7
            && pressed
            && !repeat
            && !ui_capturing
            && self.playtest.is_some()
            && !self.playtest.as_ref().is_some_and(|pt| pt.menu_open())
        {
            let now = Instant::now();
            let debounced = self
                .live_switch_last
                .is_some_and(|last| now.duration_since(last).as_secs_f32() < LIVE_COMBAT_TOGGLE_DEBOUNCE_S);
            if !debounced {
                self.live_switch_last = Some(now);
                let next = !self.playtest.as_ref().is_some_and(|pt| pt.is_live_enabled());
                self.apply_live_combat_mode(next, true, true);
            }
            return false;
        }
        if !ui_capturing
            && let Some(pt) = self.playtest.as_mut()
            && pt.on_key(code, pressed, repeat, shift, alt, &mut self.scene, self.play.as_mut())
        {
            if !pressed {
                self.keys.remove(&code);
            }
            if let Some(enabled) = self.overlay.as_mut().and_then(|o| o.take_redeemed_combat_toggle()) {
            self.apply_live_combat_mode(enabled, true, false);
        }
        if self.overlay.as_mut().is_some_and(|o| o.take_open_redemption_menu_request()) {
            self.open_redemption_menu();
        }
        self.sync_overlay_hud_flags();
            return false;
        }
        if pressed {
            match code {
                // Only exit on bare Escape in standalone model/area viewer mode (no PlayUi overlay);
                // in live `--play --scripts` gameplay Escape toggles the vanilla Options menu cleanly.
                KeyCode::Escape if !repeat && self.overlay.is_none() => return true,
                KeyCode::KeyP if !repeat => println!("--camera {}", self.camera.describe()),
                KeyCode::Space if !repeat => self.paused = !self.paused,
                KeyCode::KeyE if !repeat && !ui_capturing => {
                    if let Some(play) = self.play.as_mut().filter(|p| p.driving) {
                        // The server's area walked on: its door/placeable/NPC, by the client's action message.
                        let line = if play.world.is_server() || self.overlay.is_some() {
                            self.overlay
                                .as_mut()
                                .and_then(|o| o.use_door_ahead(play))
                                .or_else(|| play.use_door(&mut self.scene))
                        } else {
                            play.use_door(&mut self.scene)
                        };
                        if let Some(line) = line {
                            println!("{line}");
                        }
                    }
                }
                KeyCode::KeyG if !repeat => {
                    if let Some(play) = self.play.as_mut().filter(|p| p.driving) {
                        let ground = play.world.ground(self.overlay.as_deref().and_then(|o| o.walking_area()));
                        let found = Route::to_next_waypoint(ground, &mut play.paths, &play.walker, play.player.pos, &mut play.waypoint);
                        match found {
                            Some((route, tag, at)) => {
                                println!("walking to waypoint {tag} at {:.2},{:.2},{:.2}: {} points", at.x, at.y, at.z, route.points.len());
                                play.route = Some(route);
                            }
                            None => println!("no waypoint the pathfinder reaches (G needs the area's objects)"),
                        }
                    }
                }
                KeyCode::CapsLock if !repeat => {
                    if !ui_capturing {
                        self.toggle_free_look();
                    }
                }
                // In live gameplay (`overlay.is_some()`), `Tab` is Switch Party Member / Redeemed
                // Controls Menu and must never silently strand the player in Free Camera; only `F1`
                // toggles Free Camera during live RPG play.
                KeyCode::F1 if !repeat => {
                    if let Some(play) = &mut self.play {
                        play.driving = !play.driving;
                        println!("{}", if play.driving { "playing (F1: free camera)" } else { "free camera (F1 / Esc: play)" });
                        if let Some(o) = self.overlay.as_mut() {
                            o.show_bark(if play.driving { "PLAY CAMERA" } else { "FREE CAMERA (F1 / ESC TO RETURN)" }, 2.4);
                        }
                    }
                }
                KeyCode::Tab if !repeat && self.overlay.is_none() => {
                    if let Some(play) = &mut self.play {
                        play.driving = !play.driving;
                        println!("{}", if play.driving { "playing (Tab: free camera)" } else { "free camera (Tab: play)" });
                    }
                }
                // F4: keymap.2da's Quicksave (0xda); F5 is its QUICKLOAD, the overlay's (play_ui.rs).
                KeyCode::F4 if !repeat && self.quicksave && self.save_slot.is_some() && self.overlay.is_some() => {
                    if let Some(request) = self.overlay.as_mut().and_then(|o| o.quicksave()) {
                        self.save_now(request);
                    }
                }
                KeyCode::F4 if !repeat => {
                    let t_total = Instant::now();
                    if let Some(o) = self.overlay.as_mut() {
                        o.sync_before_save();
                    }
                    match (&self.save_game, &self.play) {
                        (Some(save), Some(play)) => {
                            self.save_in_progress = true;
                            let res = save(play, self.overlay.as_ref().and_then(|o| o.server()));
                            self.save_in_progress = false;
                            let mut ev = crate::perf_telemetry::take_last_save_stage_timings().unwrap_or_default();
                            ev.mode = "quicksave".into();
                            if ev.module.is_empty() {
                                ev.module = self.scene.area_module.clone();
                            }
                            ev.ok = res.is_ok();
                            ev.total_ms = t_total.elapsed().as_secs_f32() * 1000.0;
                            self.telemetry.record_save(ev);
                            match res {
                                Ok(line) => println!("{line}"),
                                Err(e) => eprintln!("save: {e}"),
                            }
                        }
                        _ => println!("F4 saves the game with --save SAVEDIR --play --save-to DIR"),
                    }
                }
                KeyCode::F9 if !repeat => {
                    let msg = self.telemetry.trigger_manual_snapshot_and_toggle_echo();
                    println!("{msg}");
                    if let Some(o) = self.overlay.as_mut() {
                        o.show_bark("PERF TELEMETRY SNAPSHOT SAVED", 2.0);
                    }
                }
                KeyCode::F12 if !repeat => {
                    if let Some(a) = &mut self.active {
                        self.shots += 1;
                        let path = std::path::PathBuf::from(format!("redemption-{}.png", self.shots));
                        let mut options = self.options.clone();
                        options.width = a.config.width;
                        options.height = a.config.height;
                        let overlay = &mut self.overlay;
                        let playtest = &mut self.playtest;
                        let cam_ref = &self.camera;
                        let ui_capturing = overlay.as_ref().is_some_and(|o| matches!(o.input_class(), crate::gamepad::Class::Gui | crate::gamepad::Class::Dialog));
                        let mut pass = |device: &wgpu::Device, queue: &wgpu::Queue, view: &wgpu::TextureView, size: (u32, u32)| {
                            if let Some(o) = overlay.as_mut() {
                                o.draw(device, queue, view, crate::gpu::COLOUR_FORMAT, size, options.gamma);
                            }
                            if !ui_capturing
                                && let Some(pt) = playtest.as_mut()
                                && pt.is_live_enabled()
                            {
                                pt.draw(device, queue, view, crate::gpu::COLOUR_FORMAT, size, options.gamma, cam_ref);
                            }
                        };
                        match a.gpu.screenshot_overlaid(&self.scene, &self.camera, &options, &path, &mut pass) {
                            Ok(()) => println!("wrote {} (--camera {})", path.display(), self.camera.describe()),
                            Err(e) => eprintln!("screenshot: {e}"),
                        }
                    }
                }
                _ => {}
            }
            self.keys.insert(code);
        } else {
            self.keys.remove(&code);
        }
        false
    }
}

impl ApplicationHandler for Viewer {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.active.is_some() || self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title(&self.title)
            .with_inner_size(winit::dpi::PhysicalSize::new(self.options.width, self.options.height))
            .with_window_icon(crate::winit_loop::app_icon());
        let window = match crate::winit_loop::window(event_loop, attributes) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("error: {e}");
                event_loop.exit();
                return;
            }
        };
        window.set_visible(true);
        self.window = Some(window.clone());
        if let Err(e) = self.init_gpu(window) {
            eprintln!("error: {e}");
            event_loop.exit();
            return;
        }
        self.last = Instant::now();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let Some(exo) = self.exo.as_mut() {
            exo.window_event(&event);
        }
        match event {
            WindowEvent::CloseRequested => {
                if let Some(t) = self.takeover.as_mut() {
                    t.cancel_all("window closed");
                }
                event_loop.exit()
            }
            WindowEvent::Focused(gained) => {
                if !gained {
                    // Always drop held keys, mouse-look and stale hover state when losing OS focus,
                    // even when PauseOnFocusLoss is off, so returning to the window never clicks through or sticks.
                    self.keys.clear();
                    self.left_held = false;
                    self.look_raw = false;
                    self.mouse = Vec2::ZERO;
                    self.update_look();
                    if let Some(o) = self.overlay.as_mut() {
                        o.focus_lost();
                    }
                    self.arcade.on_focus_lost();
                }
                if let Some(t) = self.takeover.as_mut() {
                    t.focus(gained);
                }
                if !gained
                    && let Some(pt) = self.playtest.as_mut()
                {
                    pt.on_focus_lost();
                }
                self.focus_changed(gained);
            }
            WindowEvent::CursorLeft { .. } => {
                if let Some(pt) = self.playtest.as_mut() {
                    pt.on_cursor_left();
                }
                if let Some(o) = self.overlay.as_mut() {
                    o.cursor_left();
                }
            }
            WindowEvent::Resized(size) => {
                self.minimized = size.width == 0 || size.height == 0;
                if !self.minimized {
                    if let Some(a) = &mut self.active
                        && !a.gpu.is_device_lost()
                    {
                        a.config.width = size.width;
                        a.config.height = size.height;
                        a.surface.configure(&a.gpu.device, &a.config);
                    }
                    if let Some(pt) = self.playtest.as_mut() {
                        pt.on_resized((size.width, size.height));
                    }
                    if let Some(o) = self.overlay.as_mut() {
                        o.resized((size.width, size.height));
                    }
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } if self.loading_waiting() => {
                self.left_held = false;
                if state == ElementState::Pressed {
                    self.loading_click_down = true;
                } else if std::mem::take(&mut self.loading_click_down) {
                    self.confirm_loading_screen();
                }
            }
            WindowEvent::KeyboardInput { ref event, .. } if self.loading_waiting() => {
                if event.state == ElementState::Pressed
                    && !event.repeat
                    && let PhysicalKey::Code(KeyCode::Space | KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::KeyA) = event.physical_key
                {
                    self.confirm_loading_screen();
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. }
                if self.loading_waiting() =>
            {
                self.look_raw = false;
                self.update_look();
            }
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::CursorMoved { .. } if self.loading_waiting() => {}
            WindowEvent::MouseInput { state, button: MouseButton::Right, .. } => {
                self.handle_mouse_button(MouseButton::Right, state == ElementState::Pressed);
            }
            WindowEvent::CursorMoved { position, .. } => {
                let window = self.active.as_ref().map_or((self.options.width, self.options.height), |a| (a.config.width, a.config.height));
                if self.arcade.is_active() {
                    let _ = self.arcade.on_cursor_moved(position.x as f32, position.y as f32, window);
                    return;
                }
                if let Some(pt) = self.playtest.as_mut() {
                    pt.on_mouse_move(position.x as f32, position.y as f32, window);
                }
                if let Some(o) = self.overlay.as_mut() {
                    o.mouse_move(position.x as f32, position.y as f32, window);
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } if self.takeover.is_some() => {
                self.left_held = false;
                if state == ElementState::Released
                    && let Some(t) = self.takeover.as_mut()
                {
                    t.cancel("left button");
                }
            }
            WindowEvent::KeyboardInput { ref event, .. } if self.takeover.is_some() => {
                if event.state == ElementState::Pressed
                    && let Some(t) = self.takeover.as_mut()
                {
                    if event.physical_key == PhysicalKey::Code(KeyCode::Escape) {
                        t.cancel("Esc");
                    } else if let PhysicalKey::Code(code) = event.physical_key
                        && let Some(e) = crate::overlay::cancel_event_of(code)
                    {
                        t.input_event(e);
                    }
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Middle, .. } => {
                self.handle_mouse_button(MouseButton::Middle, state == ElementState::Pressed);
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                self.handle_mouse_button(MouseButton::Left, state == ElementState::Pressed);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if self.arcade.is_active() {
                    return;
                }
                let up = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y > 0.0,
                    MouseScrollDelta::PixelDelta(p) => p.y > 0.0,
                };
                let (_, _, ui_capturing) = self.overlay_input_state();
                let bar_scrolled = !ui_capturing
                    && self.playtest.as_mut().is_some_and(|pt| {
                        pt.is_live_enabled() && pt.on_mouse_wheel(up, &mut self.scene, self.play.as_mut())
                    });
                if !bar_scrolled
                    && let Some(o) = self.overlay.as_mut()
                {
                    o.wheel(up);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else { return };
                let pressed = event.state == ElementState::Pressed;
                if self.handle_key(code, pressed, event.repeat, event.text.as_deref()) {
                    event_loop.exit();
                }
            }
            WindowEvent::RedrawRequested => {
                if self.loading_waiting() {
                    self.step();
                    if self.loading_waiting() {
                        self.present_loading();
                        return;
                    }
                }
                if self.takeover.is_none()
                    && let Some(o) = self.overlay.as_mut()
                {
                    self.takeover = o.takeover();
                    if self.takeover.is_some() {
                        self.arcade_black_handoff = 0;
                        self.takeover_pacer.reset();
                        // Drain Pause(MOVIE_OR_LOAD) / CutsceneSilence BEFORE the takeover plays frame 0!
                        if let Some(f) = &mut self.flush_sound {
                            f(&self.scene);
                        }
                    }
                }
                if let Some(t) = self.takeover.as_mut() {
                    let live = t.step();
                    if live {
                        if !self.ensure_gpu() {
                            return;
                        }
                        let minimized = self.minimized;
                        let Some(a) = &mut self.active else { return };
                        let Some(frame) = Self::acquire_frame(a, minimized) else { return };
                        let view = frame.texture.create_view(&Default::default());
                        if let Some(t) = self.takeover.as_mut() {
                            t.draw(&a.gpu.device, &a.gpu.queue, &view, a.config.format, (a.config.width, a.config.height));
                        }
                        frame.present();
                        self.takeover_pacer.pace();
                    } else if let Some(t) = self.takeover.take() {
                        let seconds = t.finish();
                        if let Some(o) = self.overlay.as_mut() {
                            o.takeover_done(seconds);
                        }
                        if let Some(f) = &mut self.flush_sound {
                            f(&self.scene);
                        }
                        self.takeover_pacer.reset();
                        self.frame_pacer.reset();
                        self.last = Instant::now();
                    }
                    return;
                }
                let t_redraw_start = Instant::now();
                self.step();
                self.requests();
                if self.leave_to_menu || self.poll_hot_reload() {
                    event_loop.exit();
                    return;
                }
                if let Some(f) = &mut self.on_frame {
                    f(&self.scene, &self.camera, self.play.as_ref());
                }
                if !self.ensure_gpu() {
                    return;
                }
                let minimized = self.minimized;
                let Some(a) = &mut self.active else { return };
                let t_acq = Instant::now();
                let Some(frame) = Self::acquire_frame(a, minimized) else { return };
                let acquire_ms = t_acq.elapsed().as_secs_f32() * 1000.0;
                let view = frame.texture.create_view(&Default::default());
                if self.arcade.is_active() {
                    self.arcade.draw(&a.gpu.device, &a.gpu.queue, &view, a.config.format, (a.config.width, a.config.height));
                    frame.present();
                    return;
                }
                if self.arcade_black_handoff > 0 || self.pending_travel.is_some() {
                    let mut encoder = a.gpu.device.create_command_encoder(&Default::default());
                    drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("space combat cinema black handoff"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    }));
                    a.gpu.queue.submit([encoder.finish()]);
                    frame.present();
                    self.arcade_black_handoff = self.arcade_black_handoff.saturating_sub(1);
                    return;
                }
                let mut options = self.options.clone();
                options.width = a.config.width;
                options.height = a.config.height;
                if let Some(change) = self.overlay.as_mut().and_then(|o| o.video_effect()) {
                    crate::effects::apply_script_effect(&mut a.gpu, change);
                }
                if let Some(o) = self.overlay.as_mut() {
                    o.apply_telos_golem_vision(a.gpu.frame_effects_mut(), &mut self.camera);
                }
                a.gpu.render(&self.scene, &self.camera, &options, &view, a.config.format);
                let gpu_t = a.gpu.last_frame_telemetry();
                if gpu_t.dynamic_pbr_mounts > 0 {
                    let audit = a.gpu.audit_placeable_integrity(
                        &self.scene,
                        &self.scene.area_module,
                        "dynamic_pbr_mount",
                    );
                    self.telemetry.record_asset_integrity(audit);
                }
                let t_gui = Instant::now();
                let ui_capturing = self.overlay.as_deref().is_some_and(|o| {
                    classify_overlay_input(o.input_class()).1 || o.suppress_overlay_hud()
                });
                let hide_vanilla_hud = self.playtest.as_ref().is_some_and(|p| p.is_live_enabled() && p.wants_combat_hud());
                let hide_vanilla_action_bar = self.playtest.as_ref().is_some_and(|p| p.is_live_enabled() && p.wants_hide_vanilla_action_bar());
                let engaged = self.playtest.as_ref().is_some_and(|p| p.is_live_enabled() && p.in_active_combat());
                if let Some(o) = self.overlay.as_mut() {
                    o.set_hide_vanilla_hud(hide_vanilla_hud);
                    o.set_hide_vanilla_action_bar(hide_vanilla_action_bar);
                    o.set_redeemed_combat_engaged(engaged);
                    o.draw(&a.gpu.device, &a.gpu.queue, &view, a.config.format, (a.config.width, a.config.height), options.gamma);
                }
                if !ui_capturing
                    && let Some(pt) = self.playtest.as_mut()
                    && pt.is_live_enabled()
                {
                    pt.draw(&a.gpu.device, &a.gpu.queue, &view, a.config.format, (a.config.width, a.config.height), options.gamma, &self.camera);
                }
                let gui_pass_ms = t_gui.elapsed().as_secs_f32() * 1000.0;
                let t_pres = Instant::now();
                frame.present();
                let present_ms = acquire_ms + t_pres.elapsed().as_secs_f32() * 1000.0;
                let total_ms = t_redraw_start.elapsed().as_secs_f32() * 1000.0;
                let ov_t = self.overlay.as_deref().map_or_default(|o| o.frame_telemetry());
                let player_xy = self
                    .play
                    .as_ref()
                    .map_or([self.camera.position.x, self.camera.position.y], |p| [p.player.pos.x, p.player.pos.y]);
                let sample = crate::perf_telemetry::FrameSample {
                    frame_index: 0,
                    elapsed_s: 0.0,
                    module: crate::perf_telemetry::FixedStr::from_str_trunc(&self.scene.area_module),
                    player_xy,
                    camera_xyz: self.camera.position.to_array(),
                    camera_yaw: self.camera.yaw,
                    fps_limit: self.fps_limit,
                    redeemed_combat: self.playtest.as_ref().is_some_and(|p| p.is_live_enabled()),
                    total_ms,
                    ui_sim_ms: self.last_step_ui_sim_ms,
                    sim_ms: ov_t.sim_ms,
                    ai_update_ms: ov_t.ai_update_ms,
                    path_ms: ov_t.path_ms,
                    script_ms: ov_t.script_ms,
                    client_pump_ms: ov_t.client_pump_ms,
                    hud_sync_ms: ov_t.hud_sync_ms,
                    play_ms: self.last_step_play_ms,
                    scene_update_ms: self.last_step_scene_ms,
                    gpu_cpu_ms: gpu_t.gpu_cpu_ms,
                    gpu_prep_ms: gpu_t.prep_ms,
                    gpu_skin_ms: gpu_t.skin_ms,
                    gpu_unif_ms: gpu_t.unif_ms,
                    pbr_prepare_ms: gpu_t.pbr_prep_ms,
                    pbr_skin_ms: gpu_t.pbr_skin_ms,
                    pbr_lights_ms: gpu_t.pbr_lights_ms,
                    shadow_pass_ms: gpu_t.enc_shadow_ms,
                    main_pass_ms: gpu_t.enc_scene_ms,
                    submit_ms: gpu_t.submit_ms,
                    gui_pass_ms,
                    present_ms,
                    counters: crate::perf_telemetry::FrameCounters {
                        instances: self.scene.instances.len() as u32,
                        items: self.scene.items.len() as u32,
                        lights: self.scene.lights.len() as u32,
                        emitters: self.scene.emitters.len() as u32,
                        vanilla_draws: gpu_t.vanilla_draws,
                        vanilla_tris: gpu_t.vanilla_tris,
                        pbr_draws: gpu_t.pbr_draws,
                        pbr_tris: gpu_t.pbr_tris,
                        shadow_draws: gpu_t.vanilla_shadow_draws + gpu_t.pbr_shadow_draws,
                        shadow_tris: gpu_t.vanilla_shadow_tris + gpu_t.pbr_shadow_tris,
                        pbr_instances: gpu_t.pbr_instances,
                        pbr_skinned_instances: gpu_t.pbr_skinned_instances,
                        pbr_skinned_verts: gpu_t.pbr_skinned_verts,
                        path_calls: ov_t.path_calls,
                        dynamic_pbr_mounts: gpu_t.dynamic_pbr_mounts,
                        pso_compiles: gpu_t.pso_compiles,
                        texture_uploads: gpu_t.texture_uploads,
                        creature_rebuilds: ov_t.creature_rebuilds,
                    },
                    causes: crate::perf_telemetry::HitchCauses::default(),
                    top_stage: crate::perf_telemetry::StageKind::Unknown,
                    slow_entity: ov_t.slow_entity,
                    slow_script: ov_t.slow_script,
                };
                self.telemetry.record_frame(sample);
                self.frames += 1;
                let elapsed = self.fps_since.elapsed().as_secs_f32();
                if elapsed >= 0.5 {
                    a.window.set_title(&format!("{}{} - {:.0} fps", self.title, self.playtest_title, self.frames as f32 / elapsed));
                    self.frames = 0;
                    self.fps_since = Instant::now();
                }
                self.frame_pacer.pace();
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _event_loop: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        if let (Some(exo), DeviceEvent::MouseMotion { delta }) = (self.exo.as_mut(), &event) {
            exo.mouse_motion(delta.0 as i32, delta.1 as i32);
        }
        if let DeviceEvent::MouseMotion { delta } = event
            && self.looking
        {
            match self.play.as_mut().filter(|p| p.driving) {
                // Mouse look: the travel reaches the follow camera at the next frame.
                Some(_) => self.mouse += Vec2::new(delta.0 as f32, delta.1 as f32),
                None => {
                    self.camera.yaw -= delta.0 as f32 * 0.15;
                    self.camera.pitch = (self.camera.pitch - delta.1 as f32 * 0.15).clamp(-89.0, 89.0);
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.poll_hot_reload() {
            event_loop.exit();
            return;
        }
        if let (Some(cursor), Some(a)) = (self.cursor_pending.take(), &self.active) {
            use crate::overlay::WindowCursor;
            // The cursor is held in the window only while the overlay asks for it (a minigame).
            let grab = matches!(cursor, WindowCursor::Grabbed);
            if grab != self.cursor_grabbed {
                let mode = if grab { winit::window::CursorGrabMode::Confined } else { winit::window::CursorGrabMode::None };
                match a.window.set_cursor_grab(mode) {
                    Ok(()) => self.cursor_grabbed = grab,
                    Err(e) => eprintln!("window: cursor grab {mode:?}: {e}"),
                }
            }
            match cursor {
                WindowCursor::Hidden | WindowCursor::Grabbed => a.window.set_cursor_visible(false),
                WindowCursor::Default => {
                    a.window.set_cursor_visible(true);
                    a.window.set_cursor(winit::window::Cursor::Icon(winit::window::CursorIcon::Default));
                }
                WindowCursor::Image(i) => match winit::window::CustomCursor::from_rgba(i.rgba, i.width as u16, i.height as u16, i.hot_x as u16, i.hot_y as u16) {
                    Ok(source) => {
                        a.window.set_cursor_visible(true);
                        a.window.set_cursor(winit::window::Cursor::Custom(event_loop.create_custom_cursor(source)));
                    }
                    Err(e) => eprintln!("window: cursor: {e}"),
                },
            }
        }
        // SetMousePos's warp: `warp_pending` (from overlay) is bottom-up and flipped by `warp_position`,
        // while `exo_warp` (from `WinitDevices::warp_cursor`) is already top-down client `(x, y)`.
        let exo_warp = self.exo.as_mut().and_then(|e| e.devices.warp_request.take());
        let target_warp = self
            .warp_pending
            .take()
            .map(|p| (p, true))
            .or_else(|| exo_warp.map(|p| (p, false)));
        if let (Some(((x, y), flip_y)), Some(a)) = (target_warp, &self.active) {
            let height = a.window.inner_size().height as i32;
            if a.window.has_focus() {
                let (tx, ty) = if flip_y { crate::overlay::warp_position((x, y), height) } else { (x, y) };
                let to = winit::dpi::PhysicalPosition::new(tx, ty);
                match a.window.set_cursor_position(to) {
                    Ok(()) => println!("window: the cursor moved to ({}, {}) (SetMousePos)", to.x, to.y),
                    Err(e) => eprintln!("window: the cursor was not moved to ({tx}, {ty}): {e}"),
                }
            } else {
                println!("window: the cursor warp to ({x}, {}) left: the window has no focus", height - 1 - y);
            }
        }
        if let Some(window) = self.active.as_ref().map(|a| &a.window).or(self.window.as_ref()) {
            window.request_redraw();
        }
    }
}

/// Pure viewer-level transient deferral predicate for live hot-reload polling.
#[allow(clippy::too_many_arguments)]
fn hot_reload_viewer_defer_reason(
    save_in_progress: bool,
    takeover_active: bool,
    arcade_active: bool,
    pending_travel: bool,
    loading_active: bool,
    movies_pending: bool,
    playtest_ui_capture: bool,
    leave_to_menu: bool,
) -> Option<&'static str> {
    if save_in_progress {
        Some("active save write in progress")
    } else if takeover_active {
        Some("movie or cutscene takeover playing")
    } else if arcade_active {
        Some("3D arcade minigame in progress")
    } else if pending_travel {
        Some("module transition pending")
    } else if loading_active {
        Some("loading screen active")
    } else if movies_pending {
        Some("cutscene movie pending")
    } else if playtest_ui_capture {
        Some("redeemed overlay or wheel active")
    } else if leave_to_menu {
        Some("returning to main menu")
    } else {
        None
    }
}

/// Hysteresis rising-edge detector for analog controller triggers `(LT, RT)` in `0.0..=1.0`.
/// Returns `(next_down, pressed_edges)`.
pub(crate) fn step_triggers(prev: (bool, bool), triggers: (f32, f32)) -> ((bool, bool), (bool, bool)) {
    let edge = |was: bool, v: f32| {
        let now = if was { v > 0.3 } else { v > 0.5 };
        (now, now && !was)
    };
    let (l_now, l_press) = edge(prev.0, triggers.0);
    let (r_now, r_press) = edge(prev.1, triggers.1);
    ((l_now, r_now), (l_press, r_press))
}

/// What --play's camera is made like once no conversation camera holds the view: the last camera drawn (its near
/// and far planes) at the module camera's own field of view. The conversation's cameras (a placed camera's, the
/// animated one's, the dialogue camera's angles) have their own and the module camera (CClientExoApp::
/// GetModuleCamera, whose fov ProcessInput's pick and GetReticlePoint project with: play_ui.rs `style_fov`) keeps
/// the camera style's; drawing the play with the last conversation camera's (40 after the prologue's opening)
/// put what the player sees out of step with what the mouse picks and where the reticles go (the user's 15c).
fn play_like(current: &Camera, play_fov: f32) -> Camera {
    Camera { fov: play_fov, ..current.clone() }
}

/// O(1) per-frame check deciding whether `tsl-sim` party vitals or active leader changed since
/// `last_snap`, requiring an immediate same-frame [`SimPartySnapshot`] push BEFORE
/// `PlaytestHook::post_play_frame()` ticks FP regen / Redeemed combat and flushes `sync_pc_vitals`.
///
/// Without this same-frame check, a `tsl-sim` `EffectHeal` (such as the `152har` Harbinger
/// repaired medical droid `g_assassindrd01`, `a_koltoheal`, vanilla Force Heal, or Medpacs)
/// landing between 150 ms snapshot polls gets overwritten back down to stale pre-heal HP whenever
/// Redeemed's out-of-combat FP regen (7.0 FP/s = 1 integer tick every 143 ms < 150 ms!) or combat
/// FP spend/refund sets `sim_vitals_dirty = true` and writes `(pc_id, stale_hp, new_fp)` to sim!
fn sim_snapshot_needs_immediate_sync(server: &tsl_sim::server::Server, last_snap: Option<&SimPartySnapshot>) -> bool {
    let controlled = server.party.controlled_creature();
    if controlled == tsl_nwscript::commands::INVALID {
        return false;
    }
    let Some(snap) = last_snap else {
        return true;
    };
    if snap.pc_id != controlled {
        return true;
    }
    let Some(area) = server.area.as_ref() else {
        return false;
    };
    let live_pc_hp = area.creature(tsl_world::ObjectId(controlled)).map(|c| {
        (c.data.object.current_hit_points() as i32).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
    });
    if live_pc_hp.is_some_and(|hp| hp != snap.current_hp) {
        return true;
    }
    if server.area_header.has_mini_game == 0 {
        for comp in &snap.companions {
            let live_comp_hp = area.creature(tsl_world::ObjectId(comp.sim_id)).map(|c| {
                (c.data.object.current_hit_points() as i32).clamp(0, i32::from(i16::MAX)) as i16
            });
            if live_comp_hp != Some(comp.current_hp) {
                return true;
            }
        }
    }
    false
}

/// Keeps `last_snap` in lockstep with `o.sync_pc_vitals(sim_id, hp, fp)` by reading the exact
/// post-writeback `current_hit_points()` and `current_force_points` from `tsl-sim`, so Redeemed
/// writebacks (including Valor / Min1HP clamping) never cause spurious re-snapshots while any
/// genuine `tsl-sim` HP change triggers an immediate same-frame snapshot.
fn sync_snap_vitals_from_server(
    last_snap: Option<&mut SimPartySnapshot>,
    server: Option<&tsl_sim::server::Server>,
    sim_id: u32,
) {
    let Some(snap) = last_snap else {
        return;
    };
    if snap.pc_id != sim_id {
        return;
    }
    if let Some((live_hp, live_fp)) = server
        .and_then(|s| s.area.as_ref())
        .and_then(|a| a.creature(tsl_world::ObjectId(sim_id)))
        .map(|c| {
            let hp = (c.data.object.current_hit_points() as i32)
                .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            let fp = c.data.stats.rules.current_force_points.max(0);
            (hp, fp)
        })
    {
        snap.current_hp = live_hp;
        snap.current_fp = live_fp;
    }
}

#[cfg(test)]
mod play_camera_tests {
    use super::*;

    /// After the prologue's opening conversation (its last camera: placed camera 31, fov 40) the play camera is
    /// at the module's field of view again, its planes kept.
    #[test]
    fn the_play_camera_takes_back_the_module_field_of_view() {
        let mut last = Camera::new(glam::Vec3::new(53.67, 76.13, 2.8), 88.9, -3.4);
        last.fov = 40.0;
        last.near = 0.25;
        let like = play_like(&last, 55.0);
        assert_eq!((like.fov, like.near, like.far), (55.0, 0.25, last.far));
    }

    #[test]
    fn controller_triggers_fire_rising_edge_with_hysteresis() {
        let (down, edges) = step_triggers((false, false), (0.2, 0.49));
        assert_eq!((down, edges), ((false, false), (false, false)));
        // Pulling RT past 0.5 triggers a single rising edge.
        let (down, edges) = step_triggers(down, (0.0, 0.75));
        assert_eq!((down, edges), ((false, true), (false, true)));
        // Staying above 0.3 stays latched without refiring.
        let (down, edges) = step_triggers(down, (0.0, 0.35));
        assert_eq!((down, edges), ((false, true), (false, false)));
        // Releasing below 0.3 resets latch; pulling LT fires left rising edge.
        let (down, edges) = step_triggers(down, (0.8, 0.1));
        assert_eq!((down, edges), ((true, false), (true, false)));
        // Pulling RT again after release refires RT cleanly while LT stays held.
        let (down, edges) = step_triggers(down, (0.6, 0.9));
        assert_eq!((down, edges), ((true, true), (false, true)));
    }
}

#[cfg(test)]
mod redeemed_platform_tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    use crate::gamepad::{Class, FakePad, PadFrame};
    use tsl_world::properties::ItemProperty;
    use tsl_world::{Creature, Item, ObjectId};

    fn blank_server() -> tsl_sim::server::Server {
        let mut area = tsl_sim::area::Area::new(
            tsl_world::Area::new(ObjectId(1)),
            tsl_walkmesh::Area {
                rooms: Vec::new(),
                materials: tsl_walkmesh::SurfaceMaterials::from_masks(tsl_walkmesh::MaterialMasks {
                    walkable: 0,
                    walk_check: 0,
                    line_of_sight: 0,
                    all: 0,
                }),
            },
        );
        area.list.clear();
        tsl_sim::server::Server {
            module: tsl_sim::server::Module::default(),
            area: Some(area),
            area_header: tsl_world::Area::new(ObjectId(1)),
            area_paths: None,
            area_map: None,
            globals: tsl_nwscript::commands::globals::Image::default(),
            factions: tsl_nwscript::commands::factions::Table::default(),
            clock: tsl_sim::clock::WorldTimer::default(),
            events: tsl_sim::events::Queue::default(),
            ai: tsl_sim::events::AiLists::default(),
            states: std::collections::HashMap::new(),
            party: tsl_sim::server::Party::default(),
            ids: tsl_world::ObjectIds::default(),
            rand_seed: 0,
            effect_counter: 1,
            sanctuary: Vec::new(),
            load_from_save: false,
            run_script_var: 0,
            script_params: [0; 5],
            script_string: Vec::new(),
            script_params_unknown: false,
            return_strref: [0; 3],
            load: tsl_sim::server::LoadKind::Templates,
            made: Vec::new(),
            git_creatures: Vec::new(),
            warnings: Vec::new(),
            visited: std::collections::HashMap::new(),
            player_override: None,
            save_dir: None,
            rules: tsl_world::rules::TableSet::new(1),
            resman: tsl_resman::ResMan::new(std::path::PathBuf::new()),
            game: std::path::PathBuf::new(),
            dialogue: Default::default(),
            tokens: Default::default(),
            token_names: None,
            client_attacks: Vec::new(),
            client_last_targets: Vec::new(),
            client_notes: Vec::new(),
            client_power_items: Vec::new(),
            client_combat: Default::default(),
            client: None,
            movies: Default::default(),
            pazaak: Default::default(),
            cutscene: Default::default(),
            vfx: Default::default(),
            barks: Default::default(),
            client_stores: Vec::new(),
            client_upgrades: Vec::new(),
            client_chemicals: Vec::new(),
            client_galaxy_maps: Vec::new(),
            autosave_pending: false,
            autosave_requested: false,
            presentation: Default::default(),
            temp_death: Default::default(),
            client_party_selections: Vec::new(),
            client_containers: Vec::new(),
            open_containers: Default::default(),
            client_cc: Vec::new(),
            journal_party: Default::default(),
            use_client: Default::default(),
            summary_events: Vec::new(),
            summary_received: Vec::new(),
            summary_suppressed: 0,
            excited_durations: None,
            pending_level_dlg: false,
            pending_emperor_dlg: None,
            classic_vanilla_only: false,
            coop_players: Vec::new(),
            spawned_templates: std::collections::HashMap::new(),
        }
    }

    fn add_test_creature(server: &mut tsl_sim::server::Server, mut c: Creature) {
        let oid = c.object.id;
        let id = oid.0;
        server.module.tags.add(&c.object.tag, id);
        let pathfind = tsl_sim::walker(&c, &server.rules);
        if let Some(area) = server.area.as_mut() {
            c.object.area = area.header.id;
            area.objects.insert(oid, tsl_sim::Thing::Creature(Box::new(tsl_sim::area::Creature { data: c, pathfind })));
            if !area.list.contains(&oid) {
                area.list.push(oid);
            }
        }
    }

    fn make_item(id: u32, base_item: u32, tag: &str) -> Item {
        let mut item = Item::new(ObjectId(id));
        item.base_item = base_item;
        item.object.tag = tag.as_bytes().to_vec();
        item
    }

    #[test]
    fn classify_overlay_input_maps_all_classes() {
        assert_eq!(classify_overlay_input(Class::Play), (false, false));
        assert_eq!(classify_overlay_input(Class::MiniGame), (false, true));
        assert_eq!(classify_overlay_input(Class::Gui), (false, true));
        assert_eq!(classify_overlay_input(Class::Dialog), (true, true));
    }

    #[test]
    fn sim_weapon_info_classifies_sabers_blasters_melee_and_properties() {
        let unarmed = SimWeaponInfo::unarmed();
        assert_eq!(unarmed.base_item, u32::MAX);
        assert!(!unarmed.is_lightsaber && !unarmed.is_blaster && !unarmed.is_melee && !unarmed.keen);

        let mut saber = make_item(10, 9, "g_w_dblsbr01");
        saber.upgrades = 1 << 2;
        saber.properties[1].push(ItemProperty { kind: tsl_rules::combat::PROPERTY_KEEN, upgrade_type: 0xff, ..Default::default() });
        saber.properties[1].push(ItemProperty { kind: 5, cost_value: 3, upgrade_type: 0xff, ..Default::default() }); // +3 enhancement (atk & dmg)
        saber.properties[1].push(ItemProperty { kind: 38, cost_value: 2, upgrade_type: 2, ..Default::default() }); // +2 atk (active upgrade slot 2)
        saber.properties[1].push(ItemProperty { kind: 11, cost_value: 4, upgrade_type: 3, ..Default::default() }); // inactive upgrade slot 3
        saber.properties[1].push(ItemProperty { kind: 11, cost_value: 2, upgrade_type: 0xff, ..Default::default() }); // +2 dmg
        saber.properties[1].push(ItemProperty { kind: 8, cost_value: 1, upgrade_type: 0xff, ..Default::default() }); // -1 atk penalty
        let info = SimWeaponInfo::from_item(&saber, None);
        assert_eq!(info.base_item, 9);
        assert_eq!(info.tag, "g_w_dblsbr01");
        assert!(info.is_lightsaber);
        assert!(info.is_double_bladed);
        assert!(info.is_melee);
        assert!(!info.is_blaster);
        assert!(info.keen);
        assert_eq!(info.atk_bonus, 3 + 2 - 1);
        assert_eq!(info.dmg_bonus, 3 + 2);

        let pistol = make_item(11, 12, "w_blaste_01");
        let p_info = SimWeaponInfo::from_item(&pistol, None);
        assert!(p_info.is_blaster);
        assert!(!p_info.is_lightsaber);
        assert!(!p_info.is_melee);

        let sword = make_item(12, 3, "g_w_vbrswrd01");
        let s_info = SimWeaponInfo::from_item(&sword, None);
        assert!(s_info.is_melee);
        assert!(!s_info.is_lightsaber);
        assert!(!s_info.is_blaster);

        // No-table fallback MUST classify Ghaffi_Stick (78) & Force_Pike (93) as 2H melee (NEVER blasters!).
        let gaffi = make_item(13, 78, "g_w_gaffi01");
        let g_info = SimWeaponInfo::from_item(&gaffi, None);
        assert!(g_info.is_melee && g_info.is_double_bladed && !g_info.is_blaster);
        assert_eq!(g_info.wield_type, 3);
        assert!(!g_info.is_single_ended_polearm(), "Ghaffi stick is double-ended");

        let pike = make_item(14, 93, "w_forcepike_01");
        let fp_info = SimWeaponInfo::from_item(&pike, None);
        assert!(fp_info.is_melee && fp_info.is_double_bladed && !fp_info.is_blaster);
        assert_eq!(fp_info.wield_type, 3);
        assert!(fp_info.is_single_ended_polearm(), "Force Pike must be single-ended polearm");

        let warblade = make_item(15, 79, "w_warblade_01");
        let wb_info = SimWeaponInfo::from_item(&warblade, None);
        assert!(wb_info.is_melee && wb_info.is_double_bladed && !wb_info.is_blaster);
        assert!(wb_info.is_single_ended_polearm(), "Wookiee Warblade must be single-ended polearm");

        let baton = make_item(16, 1, "w_stunbaton_01");
        let b_info = SimWeaponInfo::from_item(&baton, None);
        assert!(b_info.is_melee && !b_info.is_double_bladed && b_info.is_stun_baton());
        assert_eq!(b_info.wield_type, 1);

        let axe = make_item(17, 80, "w_waraxe_01");
        let a_info = SimWeaponInfo::from_item(&axe, None);
        assert!(a_info.is_melee && !a_info.is_double_bladed && a_info.is_battleaxe());
        assert_eq!(a_info.wield_type, 2);

        let short_blade = make_item(18, 5, "w_vbroshort_01");
        let sb_info = SimWeaponInfo::from_item(&short_blade, None);
        assert!(sb_info.is_melee && sb_info.is_short_blade() && !sb_info.is_stun_baton());

        // Mira's Wrist Launcher (91) & Rockets (92) extraction.
        let mut server = blank_server();
        let mut rocket = tsl_world::Item::new(tsl_world::ObjectId(0x910));
        rocket.object.tag = b"g_w_rocket01".to_vec();
        rocket.base_item = 92;
        rocket.stack_size = 4;
        server.party.items.push(rocket);
        let pc = tsl_world::Creature::new(tsl_world::ObjectId(0x1));
        let rockets = collect_party_rockets(&server, &pc);
        assert_eq!(rockets.len(), 1);
        assert_eq!(rockets[0].0, "g_w_rocket01");
        assert_eq!(rockets[0].2, "iw_rocket_001");
        assert_eq!(rockets[0].3, 4);

        // #166: Equipping a Bowcaster in inactive Weapon Set 2 (0x40000) while active slot 0x10 is
        // empty MUST yield authentic unarmed fist stats (`1d4`, zero weapon bonuses) — NEVER Bowcaster!
        let mut bowcaster = make_item(19, 17, "w_bowcstr_01");
        bowcaster.properties[1].push(ItemProperty { kind: 5, cost_value: 2, upgrade_type: 0xff, ..Default::default() });
        let bc_info = SimWeaponInfo::from_item(&bowcaster, None);
        assert!(bc_info.is_blaster && bc_info.num_dice > 0 && bc_info.dmg_bonus >= 2);
        let mut pc_alt = tsl_world::Creature::new(tsl_world::ObjectId(0x2));
        pc_alt.equipment.push((0x40000, bowcaster));
        let active_slot = pc_alt
            .equipment
            .iter()
            .find(|(s, _)| *s == 0x10)
            .map(|(_, it)| SimWeaponInfo::from_item(it, None))
            .unwrap_or_else(SimWeaponInfo::unarmed);
        assert_eq!(active_slot.base_item, u32::MAX, "Empty active slot 0x10 must be unarmed");
        assert_eq!(active_slot.damage_range(false), (1, 4), "Unarmed fists must be 1-4, never Bowcaster!");
        assert_eq!(active_slot.atk_bonus, 0);
        assert_eq!(active_slot.dmg_bonus, 0);
    }

    #[test]
    fn extract_solid_placeable_obstacles_includes_force_cages_and_skips_bodybags_and_empty_invis() {
        let mut server = blank_server();
        let area = server.area.as_mut().unwrap();
        // 1. Solid Telos Force Cage placeable (`fccage004`) with non-empty `.pwk` triangles.
        let mut cage = tsl_world::Placeable::new(ObjectId(10));
        cage.object.tag = b"ForceCage2".to_vec();
        cage.object.current_hp = 15;
        cage.object.max_hp = 15;
        cage.object.set_position(
            [(-33.26_f32).to_bits(), (-7.73_f32).to_bits(), 12.94_f32.to_bits()],
            false,
        );
        let cage_bwm = tsl_formats::bwm::Walkmesh {
            mesh_type: 0,
            use_positions: [[0.0; 3]; 2],
            world_use_positions: [[0.0; 3]; 2],
            position: [0.0; 3],
            vertices: vec![
                [1.0, 0.0, 0.0],
                [0.71, 0.71, 0.0],
                [0.53, 0.53, 0.0],
            ],
            faces: vec![[0, 1, 2]],
            materials: vec![7],
            normals: vec![[0.0, 0.0, 1.0]],
            distances: vec![0.0],
            aabbs: Vec::new(),
            aabb_root: 0,
            adjacency: Vec::new(),
            edges: Vec::new(),
            perimeters: Vec::new(),
        };
        area.statics.push(tsl_walkmesh::StaticBox {
            min: [-34.65, -8.45, 12.94],
            max: [-31.87, -6.34, 12.94],
            id: 10,
        });
        area.objects.insert(ObjectId(10), tsl_sim::Thing::Placeable(Box::new(cage)));
        area.walkmeshes.insert(ObjectId(10), tsl_sim::area::ObjectWalkmesh::Placeable(Some(cage_bwm)));

        // 2. Loot body bag (`is_body_bag = 1`) must NEVER become a solid combat obstacle.
        let mut bag = tsl_world::Placeable::new(ObjectId(11));
        bag.is_body_bag = 1;
        bag.object.tag = b"bodybag".to_vec();
        area.statics.push(tsl_walkmesh::StaticBox { min: [0.0; 3], max: [1.0; 3], id: 11 });
        area.objects.insert(ObjectId(11), tsl_sim::Thing::Placeable(Box::new(bag)));

        // 3. Empty `PLC_Invis` walkmesh (`faces = []`) must NEVER create a phantom obstacle.
        let mut invis = tsl_world::Placeable::new(ObjectId(12));
        invis.object.tag = b"invisible001".to_vec();
        invis.object.current_hp = 15;
        area.statics.push(tsl_walkmesh::StaticBox { min: [0.0; 3], max: [0.0; 3], id: 12 });
        area.objects.insert(ObjectId(12), tsl_sim::Thing::Placeable(Box::new(invis)));
        area.walkmeshes.insert(
            ObjectId(12),
            tsl_sim::area::ObjectWalkmesh::Placeable(Some(tsl_formats::bwm::Walkmesh {
                mesh_type: 0,
                use_positions: [[0.0; 3]; 2],
                world_use_positions: [[0.0; 3]; 2],
                position: [0.0; 3],
                vertices: Vec::new(),
                faces: Vec::new(),
                materials: Vec::new(),
                normals: Vec::new(),
                distances: Vec::new(),
                aabbs: Vec::new(),
                aabb_root: 0,
                adjacency: Vec::new(),
                edges: Vec::new(),
                perimeters: Vec::new(),
            })),
        );

        let obstacles = extract_solid_placeable_obstacles(area);
        assert_eq!(obstacles.len(), 1, "Only the solid Force Cage must be extracted!");
        assert_eq!(obstacles[0].tris.len(), 1);
        assert!((obstacles[0].min[0] - (-33.26 + 0.53)).abs() < 0.02);
        assert!((obstacles[0].max[0] - (-33.26 + 1.0)).abs() < 0.02);
    }

    #[test]
    fn sim_party_snapshot_from_server_extracts_pc_companions_and_all_hostiles() {
        let mut server = blank_server();
        let pc_id = ObjectId(0x100);
        let atton_id = ObjectId(0x101);
        let handmaiden_id = ObjectId(0x102);
        let sith_id = ObjectId(0x201);
        let droid_id = ObjectId(0x202);
        let beast_id = ObjectId(0x203);
        let dead_id = ObjectId(0x204);
        let friendly_id = ObjectId(0x205);

        let mut pc = Creature::new(pc_id);
        pc.object.tag = b"PLAYER".to_vec();
        pc.stats.abilities = [24, 22, 16, 24, 20, 18];
        pc.stats.good_evil = 72;
        pc.object.max_hp = 300;
        pc.object.current_hp = 265;
        pc.stats.force_points = 300;
        pc.stats.rules.current_force_points = 240;
        pc.stats.rules.class_count = 2;
        pc.stats.rules.classes[0].class = 3; // Jedi Guardian
        pc.stats.rules.classes[0].level = 15;
        pc.stats.rules.classes[0].known[0] = vec![0x1a, 0x25];
        pc.stats.rules.classes[1].class = 14; // Jedi Weapon Master
        pc.stats.rules.classes[1].level = 5;
        pc.stats.rules.classes[1].known[0] = vec![0x25, 0x19]; // 0x25 duplicate must deduplicate
        pc.stats.rules.feats = vec![0x03, 0x24, 0x105];
        pc.stats.rules.bonus_feats = vec![0x24, 0x108, 0x67]; // combines BOTH feats & bonus_feats!
        pc.equipment.push((0x10, make_item(0x300, 8, "g_w_lghtsbr01")));
        pc.equipment.push((0x20, make_item(0x301, 10, "g_w_shortsbr01")));
        pc.party_member = 1;
        pc.stats.faction = 0;

        let mut atton = Creature::new(atton_id);
        atton.object.tag = b"p_atton".to_vec();
        atton.stats.first_name = tsl_world::loc::Loc { strref: u32::MAX, strings: vec![(0, b"Atton".to_vec())], fetched: false };
        atton.object.max_hp = 220;
        atton.object.current_hp = 220;
        atton.party_member = 1;
        atton.stats.faction = 0;
        atton.equipment.push((0x10, make_item(0x302, 12, "w_blaste_atton")));

        let mut handmaiden = Creature::new(handmaiden_id);
        handmaiden.object.tag = b"p_handmaiden".to_vec();
        handmaiden.stats.first_name = tsl_world::loc::Loc { strref: u32::MAX, strings: vec![(0, b"Handmaiden".to_vec())], fetched: false };
        handmaiden.object.max_hp = 280;
        handmaiden.object.current_hp = 280;
        handmaiden.party_member = 1;
        handmaiden.stats.faction = 0;
        handmaiden.equipment.push((0x10, make_item(0x303, 7, "w_staff_hand")));

        let mut sith = Creature::new(sith_id);
        sith.object.tag = b"sith_assassin".to_vec();
        sith.stats.first_name = tsl_world::loc::Loc { strref: u32::MAX, strings: vec![(0, b"Sith Marauder".to_vec())], fetched: false };
        sith.stats.race = 6;
        sith.stats.faction = 1;
        sith.object.max_hp = 180;
        sith.object.current_hp = 180;
        sith.equipment.push((0x10, make_item(0x304, 8, "g_w_lghtsbr_red")));

        let mut droid = Creature::new(droid_id);
        droid.object.tag = b"hk_50".to_vec();
        droid.stats.race = 5; // Droid
        droid.stats.faction = 1;
        droid.object.max_hp = 140;
        droid.object.current_hp = 140;
        droid.equipment.push((0x10, make_item(0x305, 16, "w_rifle_hk")));

        let mut beast = Creature::new(beast_id);
        beast.object.tag = b"kinrath".to_vec();
        beast.stats.race = 0; // Beast
        beast.stats.faction = 1;
        beast.object.max_hp = 90;
        beast.object.current_hp = 90;

        let mut dead = Creature::new(dead_id);
        dead.object.tag = b"dead_sith".to_vec();
        dead.stats.race = 6;
        dead.stats.faction = 1;
        dead.object.max_hp = 100;
        dead.object.current_hp = 0;

        let mut friendly = Creature::new(friendly_id);
        friendly.object.tag = b"merchant".to_vec();
        friendly.stats.race = 6;
        friendly.stats.faction = 2; // Commoner/friendly
        friendly.object.max_hp = 60;
        friendly.object.current_hp = 60;

        server.party.controlled = Some(pc_id.0);
        server.party.creatures = vec![pc_id.0, atton_id.0, handmaiden_id.0];
        server.party.client_slots = vec![pc_id.0, atton_id.0, handmaiden_id.0];
        for c in [pc, atton, handmaiden, sith, droid, beast, dead, friendly] {
            add_test_creature(&mut server, c);
        }

        let scene = Scene::blank();
        let snap = SimPartySnapshot::from_server_with(&server, &scene, Some(0), None, |id| match id {
            0x101 => Some(1),
            0x102 => Some(2),
            0x201 => Some(3),
            0x202 => Some(4),
            0x203 => Some(5),
            _ => None,
        })
        .expect("snapshot built");

        assert_eq!(snap.pc_id, pc_id.0);
        assert_eq!(snap.abilities, [24, 22, 16, 24, 20, 18]);
        assert_eq!(snap.level, 20);
        assert_eq!(snap.classes, vec![(3, 15), (14, 5)]);
        assert_eq!(snap.feats, vec![0x03, 0x24, 0x105, 0x108, 0x67]);
        assert_eq!(snap.known_powers, vec![0x1a, 0x25, 0x19]);
        assert_eq!(snap.good_evil, 72);
        assert_eq!((snap.max_hp, snap.current_hp), (300, 265));
        assert_eq!((snap.max_fp, snap.current_fp), (300, 240));
        assert!(snap.main_weapon.is_lightsaber);
        assert!(snap.off_weapon.as_ref().is_some_and(|w| w.is_lightsaber && w.base_item == 10));

        assert_eq!(snap.companions.len(), 2);
        assert_eq!(snap.companions[0].sim_id, atton_id.0);
        assert_eq!(snap.companions[0].scene_inst, Some(1));
        assert!(snap.companions[0].is_ranged);
        assert_eq!(snap.companions[1].sim_id, handmaiden_id.0);
        assert_eq!(snap.companions[1].scene_inst, Some(2));
        assert!(!snap.companions[1].is_ranged);

        assert_eq!(snap.hostiles.len(), 3, "includes humanoid saber Sith, blaster droid, and beast; excludes dead & friendly");
        let h_sith = snap.hostiles.iter().find(|h| h.sim_id == sith_id.0).expect("Sith hostile");
        assert!(h_sith.is_humanoid && !h_sith.is_droid && !h_sith.is_beast && h_sith.wields_saber && !h_sith.wields_blaster);
        assert_eq!(h_sith.scene_inst, Some(3));
        assert_eq!(h_sith.name, "Sith Marauder");

        let h_droid = snap.hostiles.iter().find(|h| h.sim_id == droid_id.0).expect("Droid hostile");
        assert!(h_droid.is_droid && !h_droid.is_humanoid && !h_droid.is_beast && h_droid.wields_blaster && !h_droid.wields_saber);

        let h_beast = snap.hostiles.iter().find(|h| h.sim_id == beast_id.0).expect("Beast hostile");
        assert!(h_beast.is_beast && !h_beast.is_humanoid && !h_beast.is_droid && !h_beast.wields_saber && !h_beast.wields_blaster);
    }

    struct MockOverlay {
        class: Rc<RefCell<Class>>,
        key_calls: Rc<RefCell<Vec<(KeyCode, bool)>>>,
        server: Option<tsl_sim::server::Server>,
        prompt: Rc<RefCell<Option<(String, String)>>>,
        use_ahead_calls: Rc<RefCell<usize>>,
        hide_hud: Rc<RefCell<bool>>,
    }

    impl Overlay for MockOverlay {
        fn set_hide_vanilla_hud(&mut self, hide: bool) {
            *self.hide_hud.borrow_mut() = hide;
        }
        fn frame(&mut self, _dt: f32, _scene: &mut Scene, _play: Option<&mut Play>, _paused: bool) -> Framed {
            Framed { captured: matches!(*self.class.borrow(), Class::Gui | Class::Dialog), ..Default::default() }
        }
        fn key(&mut self, key: KeyCode, pressed: bool, _scene: &Scene, _play: Option<&mut Play>) -> bool {
            self.key_calls.borrow_mut().push((key, pressed));
            // Simulate PlayUi::key returning false on key-up, Shift, and KeyP during Dialog/Gui.
            false
        }
        fn mouse_move(&mut self, _x: f32, _y: f32, _window: (u32, u32)) {}
        fn mouse_button(&mut self, _down: bool, _scene: &Scene, _camera: &Camera, _play: Option<&mut Play>) -> bool {
            // Simulate click outside a dialog widget returning false.
            false
        }
        fn wheel(&mut self, _up: bool) {}
        fn travelled(&mut self, _module: &str, _scene: &Scene, _play: &Play) {}
        fn server(&self) -> Option<&tsl_sim::server::Server> {
            self.server.as_ref()
        }
        fn input_class(&self) -> Class {
            *self.class.borrow()
        }
        fn nearest_interact_prompt(&self, _play: &Play) -> Option<(String, String)> {
            self.prompt.borrow().clone()
        }
        fn use_door_ahead(&mut self, _play: &Play) -> Option<String> {
            *self.use_ahead_calls.borrow_mut() += 1;
            Some("mock use_door_ahead".to_string())
        }
        fn draw(&mut self, _device: &wgpu::Device, _queue: &wgpu::Queue, _target: &wgpu::TextureView, _format: wgpu::TextureFormat, _size: (u32, u32), _gamma: f32) {}
    }

    struct HookCounts {
        overlay_states: Vec<(bool, bool)>,
        snapshots: Vec<SimPartySnapshot>,
        interact_prompts: Vec<Option<(String, String)>>,
        pending_interact: bool,
        wants_combat_hud: bool,
        menu_open: bool,
        pad_calls: usize,
        mouse_calls: Vec<(MouseButton, bool)>,
        key_calls: Vec<(KeyCode, bool, bool)>,
    }

    impl Default for HookCounts {
        fn default() -> Self {
            Self {
                overlay_states: Vec::new(),
                snapshots: Vec::new(),
                interact_prompts: Vec::new(),
                pending_interact: false,
                wants_combat_hud: true,
                menu_open: false,
                pad_calls: 0,
                mouse_calls: Vec::new(),
                key_calls: Vec::new(),
            }
        }
    }

    struct MockPlaytest {
        counts: Rc<RefCell<HookCounts>>,
    }

    impl PlaytestHook for MockPlaytest {
        fn wants_combat_hud(&self) -> bool {
            self.counts.borrow().wants_combat_hud
        }
        fn menu_open(&self) -> bool {
            self.counts.borrow().menu_open
        }
        fn set_overlay_state(&mut self, in_dialog: bool, ui_capturing: bool) {
            self.counts.borrow_mut().overlay_states.push((in_dialog, ui_capturing));
        }
        fn sync_sim_snapshot(&mut self, snap: &SimPartySnapshot) {
            self.counts.borrow_mut().snapshots.push(snap.clone());
        }
        fn set_interact_prompt(&mut self, prompt: Option<(String, String)>) {
            self.counts.borrow_mut().interact_prompts.push(prompt);
        }
        fn take_interact_door_request(&mut self) -> bool {
            let mut c = self.counts.borrow_mut();
            std::mem::take(&mut c.pending_interact)
        }
        fn on_pad(
            &mut self,
            _pad_name: &str,
            _pad_ids: Option<(u16, u16)>,
            _frame: Option<&crate::gamepad::PadFrame>,
            _scene: &mut Scene,
            _play: Option<&mut Play>,
        ) -> bool {
            self.counts.borrow_mut().pad_calls += 1;
            true
        }
        fn on_key(
            &mut self,
            code: KeyCode,
            pressed: bool,
            repeat: bool,
            _shift: bool,
            _alt: bool,
            _scene: &mut Scene,
            _play: Option<&mut Play>,
        ) -> bool {
            self.counts.borrow_mut().key_calls.push((code, pressed, repeat));
            true
        }
        fn on_mouse_button(
            &mut self,
            button: MouseButton,
            pressed: bool,
            _looking: bool,
            _scene: &mut Scene,
            _play: Option<&mut Play>,
        ) -> bool {
            self.counts.borrow_mut().mouse_calls.push((button, pressed));
            true
        }
    }

    #[test]
    fn viewer_ui_capturing_blocks_pad_mouse_and_key_leaks_to_playtest() {
        let class = Rc::new(RefCell::new(Class::Dialog));
        let overlay_keys = Rc::new(RefCell::new(Vec::new()));
        let counts = Rc::new(RefCell::new(HookCounts::default()));

        let mut server = blank_server();
        let pc_id = ObjectId(0x42);
        let mut pc = Creature::new(pc_id);
        pc.stats.rules.class_count = 1;
        pc.stats.rules.classes[0].class = 3;
        pc.stats.rules.classes[0].level = 20;
        pc.object.max_hp = 300;
        pc.object.current_hp = 300;
        server.party.controlled = Some(pc_id.0);
        server.party.creatures.push(pc_id.0);
        add_test_creature(&mut server, pc);

        let mut viewer = Viewer::new(
            Scene::blank(),
            Camera::new(Vec3::ZERO, 0.0, 0.0),
            Options {
                width: 800,
                height: 600,
                samples: 1,
                fog: crate::gpu::FogMode::Off,
                gamma: 1.0,
                clear: [0.0; 3],
                glow: false,
                soft_shadows: false,
            },
            "test".into(),
        );
        viewer.overlay = Some(Box::new(MockOverlay {
            class: class.clone(),
            key_calls: overlay_keys.clone(),
            server: Some(server),
            prompt: Rc::new(RefCell::new(None)),
            use_ahead_calls: Rc::new(RefCell::new(0)),
            hide_hud: Rc::new(RefCell::new(false)),
        }));
        viewer.playtest = Some(Box::new(MockPlaytest { counts: counts.clone() }));
        let mut frame = PadFrame::default();
        frame.buttons = crate::gamepad::button::A;
        viewer.pad = Some(Box::new(FakePad::holding(frame)));

        // 1. Class::Dialog: NO pad, mouse (Right/Middle/Left), or key (key-up/Shift/KeyP) leaks to PlaytestHook!
        viewer.poll_pad();
        viewer.handle_mouse_button(MouseButton::Left, true);
        viewer.handle_mouse_button(MouseButton::Left, false);
        viewer.handle_mouse_button(MouseButton::Right, true);
        viewer.handle_mouse_button(MouseButton::Middle, true);
        viewer.handle_key(KeyCode::ShiftLeft, true, false, None);
        viewer.handle_key(KeyCode::ShiftLeft, false, false, None);
        viewer.handle_key(KeyCode::KeyP, true, false, None);
        viewer.handle_key(KeyCode::KeyF, false, false, None);
        assert_eq!(counts.borrow().pad_calls, 0, "Dialog must block pad frames from PlaytestHook::on_pad");
        assert!(counts.borrow().mouse_calls.is_empty(), "Dialog must block Left/Right/Middle clicks even outside widgets");
        assert!(counts.borrow().key_calls.is_empty(), "Dialog must block Shift, KeyP, and key-up from PlaytestHook::on_key");
        assert!(!overlay_keys.borrow().is_empty(), "Dialog still delivers pad/key navigation to overlay");

        // step() reports (in_dialog=true, ui_capturing=true) and pushes initial SimPartySnapshot.
        viewer.step();
        assert_eq!(counts.borrow().overlay_states.last().copied(), Some((true, true)));
        assert_eq!(counts.borrow().snapshots.len(), 1);
        assert_eq!(counts.borrow().snapshots[0].pc_id, pc_id.0);

        // 2. Class::Gui: STILL blocks all PlaytestHook inputs and reports (in_dialog=false, ui_capturing=true).
        *class.borrow_mut() = Class::Gui;
        viewer.poll_pad();
        viewer.handle_mouse_button(MouseButton::Left, true);
        viewer.handle_mouse_button(MouseButton::Right, true);
        viewer.handle_mouse_button(MouseButton::Middle, true);
        viewer.handle_key(KeyCode::KeyP, true, false, None);
        viewer.handle_key(KeyCode::ShiftRight, false, false, None);
        assert_eq!(counts.borrow().pad_calls, 0, "Gui must block pad frames from PlaytestHook::on_pad");
        assert!(counts.borrow().mouse_calls.is_empty(), "Gui must block mouse buttons from PlaytestHook");
        assert!(counts.borrow().key_calls.is_empty(), "Gui must block keys from PlaytestHook");
        viewer.step();
        assert_eq!(counts.borrow().overlay_states.last().copied(), Some((false, true)));

        // 3. Class::Play: inputs now reach PlaytestHook cleanly, and step() reports (false, false).
        *class.borrow_mut() = Class::Play;
        viewer.poll_pad();
        viewer.handle_mouse_button(MouseButton::Left, true);
        viewer.handle_mouse_button(MouseButton::Right, true);
        viewer.handle_mouse_button(MouseButton::Middle, true);
        viewer.handle_key(KeyCode::KeyF, true, false, None);
        assert_eq!(counts.borrow().pad_calls, 1, "Play must route pad frames to PlaytestHook");
        assert_eq!(counts.borrow().mouse_calls.len(), 3, "Play must route Left/Right/Middle clicks to PlaytestHook");
        assert_eq!(counts.borrow().key_calls, vec![(KeyCode::KeyF, true, false)]);
        viewer.step();
        assert_eq!(counts.borrow().overlay_states.last().copied(), Some((false, false)));
    }

    #[test]
    fn sim_party_snapshot_tracks_droid_control_switch_and_interact_prompts() {
        let mut server = blank_server();
        let exile_id = ObjectId(0xd0);
        let t3_id = ObjectId(0xd5);

        let mut exile = Creature::new(exile_id);
        exile.object.tag = b"PLAYER".to_vec();
        exile.stats.first_name = tsl_world::loc::Loc { strref: u32::MAX, strings: vec![(0, b"Meetra".to_vec())], fetched: false };
        exile.stats.race = 6; // Human
        exile.party_member = 1;
        exile.object.max_hp = 22;
        exile.object.current_hp = 22;

        let mut t3 = Creature::new(t3_id);
        t3.object.tag = b"p_t3m4".to_vec();
        t3.stats.first_name = tsl_world::loc::Loc { strref: u32::MAX, strings: vec![(0, b"T3-M4".to_vec())], fetched: false };
        t3.stats.race = 5; // Droid
        t3.party_member = 1;
        t3.object.max_hp = 30;
        t3.object.current_hp = 30;

        server.party.controlled = Some(exile_id.0);
        server.party.creatures = vec![exile_id.0, t3_id.0];
        server.party.client_slots = vec![exile_id.0, t3_id.0];
        add_test_creature(&mut server, exile);
        add_test_creature(&mut server, t3);

        let scene = Scene::blank();
        let snap1 = SimPartySnapshot::from_server(&server, &scene, None).expect("Exile snapshot");
        assert_eq!(snap1.pc_id, exile_id.0);
        assert_eq!(snap1.pc_name, "Meetra");
        assert!(!snap1.pc_is_droid);

        // Simulate `a_bet3m4` switching party control to T3-M4 and removing Exile from the area.
        server.area.as_mut().unwrap().objects.remove(&exile_id);
        server.party.creatures = vec![t3_id.0];
        server.party.client_slots = vec![t3_id.0];
        server.party.controlled = Some(t3_id.0);

        let snap2 = SimPartySnapshot::from_server(&server, &scene, None).expect("T3-M4 snapshot");
        assert_eq!(snap2.pc_id, t3_id.0);
        assert_eq!(snap2.pc_name, "T3-M4");
        assert!(snap2.pc_is_droid, "T3-M4 (race=5) must report pc_is_droid=true");

        // Even if `party.controlled` temporarily holds stale deleted Exile ID, fallback resolves T3-M4 cleanly!
        server.party.controlled = Some(exile_id.0);
        let snap3 = SimPartySnapshot::from_server(&server, &scene, None).expect("fallback T3-M4 snapshot");
        assert_eq!(snap3.pc_id, t3_id.0);
        assert!(snap3.pc_is_droid);
    }

    #[test]
    fn viewer_routes_interact_prompt_e_key_and_playtest_interact_request() {
        let class = Rc::new(RefCell::new(Class::Play));
        let overlay_keys = Rc::new(RefCell::new(Vec::new()));
        let prompt = Rc::new(RefCell::new(Some(("USE".to_string(), "Computer Console".to_string()))));
        let use_ahead_calls = Rc::new(RefCell::new(0usize));
        let hide_hud = Rc::new(RefCell::new(false));
        let counts = Rc::new(RefCell::new(HookCounts::default()));

        let mut viewer = Viewer::new(
            Scene::blank(),
            Camera::new(Vec3::ZERO, 0.0, 0.0),
            Options {
                width: 800,
                height: 600,
                samples: 1,
                fog: crate::gpu::FogMode::Off,
                gamma: 1.0,
                clear: [0.0; 3],
                glow: false,
                soft_shadows: false,
            },
            "test".into(),
        );
        viewer.play = Some(Play {
            player: PlayerController::new(Vec3::ZERO, 0.0),
            world: World::Server,
            walker: tsl_walkmesh::Walker::new(0, 0.35, 0.35, 1.7),
            instance: None,
            follow: FollowCamera::new(
                crate::follow::CameraStyle::default(),
                crate::follow::CameraOptions::default(),
                Vec3::ZERO,
                0.0,
                1.5,
            ),
            follow_input: FollowInput::default(),
            driving: true,
            doors: Vec::new(),
            travel: crate::player::Travel::default(),
            server_travel: true,
            route: None,
            route_detour: None,
            paths: tsl_sim::path::Paths::default(),
            waypoint: 0,
            motion: PlayMotion::default(),
            modes: crate::camera_view::ModeCameras::default(),
            party_formation: None,
            pose_override: false,
            shake_offset: Vec3::ZERO,
            speed_multiplier: 1.0,
            debilitated: false,
            stealth: false,
            stealth_run: false,
            view_override: None,
        });
        viewer.overlay = Some(Box::new(MockOverlay {
            class: class.clone(),
            key_calls: overlay_keys,
            server: Some(blank_server()),
            prompt: prompt.clone(),
            use_ahead_calls: use_ahead_calls.clone(),
            hide_hud: hide_hud.clone(),
        }));
        viewer.playtest = Some(Box::new(MockPlaytest { counts: counts.clone() }));

        // 1. In Class::Play: step() syncs hide_vanilla_hud=true, forwards nearest_interact_prompt,
        //    and drains + dispatches pending_interact -> use_door_ahead!
        counts.borrow_mut().pending_interact = true;
        viewer.step();
        assert!(*hide_hud.borrow(), "Viewer::step must sync hide_vanilla_hud=true when playtest is active");
        assert_eq!(
            counts.borrow().interact_prompts.last().cloned(),
            Some(Some(("USE".to_string(), "Computer Console".to_string()))),
            "Viewer::step must forward Overlay::nearest_interact_prompt to PlaytestHook::set_interact_prompt"
        );
        assert_eq!(*use_ahead_calls.borrow(), 1, "Pending F/A interact request must invoke Overlay::use_door_ahead");
        assert!(!counts.borrow().pending_interact, "Pending interact request must be drained");

        // 2. In Class::Dialog: step() clears prompt to None AND drains buffered pending_interact without firing!
        *class.borrow_mut() = Class::Dialog;
        counts.borrow_mut().pending_interact = true;
        viewer.step();
        assert_eq!(
            counts.borrow().interact_prompts.last().cloned(),
            Some(None),
            "Interact prompt must clear to None while dialog is open"
        );
        assert_eq!(*use_ahead_calls.borrow(), 1, "Dialog must block pending interact requests");
        assert!(!counts.borrow().pending_interact, "Dialog must still drain stale pending interact requests");

        // KeyE in Dialog must also NOT fire use_door_ahead!
        viewer.handle_key(KeyCode::KeyE, true, false, None);
        assert_eq!(*use_ahead_calls.borrow(), 1, "KeyE must be blocked while ui_capturing");

        // 3. Back to Class::Play without playtest eating KeyE: KeyE fires use_door_ahead cleanly!
        *class.borrow_mut() = Class::Play;
        viewer.playtest = None;
        viewer.handle_key(KeyCode::KeyE, true, false, None);
        assert_eq!(*use_ahead_calls.borrow(), 2, "KeyE in Class::Play must invoke Overlay::use_door_ahead");
    }

    #[test]
    fn viewer_dynamic_hide_vanilla_hud_follows_wants_combat_hud_and_gates_mouse() {
        let class = Rc::new(RefCell::new(Class::Play));
        let overlay_keys = Rc::new(RefCell::new(Vec::new()));
        let prompt = Rc::new(RefCell::new(Some(("USE".to_string(), "Computer Console".to_string()))));
        let use_ahead_calls = Rc::new(RefCell::new(0usize));
        let hide_hud = Rc::new(RefCell::new(true));
        let counts = Rc::new(RefCell::new(HookCounts { wants_combat_hud: false, ..HookCounts::default() }));

        let mut viewer = Viewer::new(
            Scene::blank(),
            Camera::new(Vec3::ZERO, 0.0, 0.0),
            Options {
                width: 800,
                height: 600,
                samples: 1,
                fog: crate::gpu::FogMode::Off,
                gamma: 1.0,
                clear: [0.0; 3],
                glow: false,
                soft_shadows: false,
            },
            "test".into(),
        );
        viewer.play = Some(Play {
            player: PlayerController::new(Vec3::ZERO, 0.0),
            world: World::Server,
            walker: tsl_walkmesh::Walker::new(0, 0.35, 0.35, 1.7),
            instance: None,
            follow: FollowCamera::new(
                crate::follow::CameraStyle::default(),
                crate::follow::CameraOptions::default(),
                Vec3::ZERO,
                0.0,
                1.5,
            ),
            follow_input: FollowInput::default(),
            driving: true,
            doors: Vec::new(),
            travel: crate::player::Travel::default(),
            server_travel: true,
            route: None,
            route_detour: None,
            paths: tsl_sim::path::Paths::default(),
            waypoint: 0,
            motion: PlayMotion::default(),
            modes: crate::camera_view::ModeCameras::default(),
            party_formation: None,
            pose_override: false,
            shake_offset: Vec3::ZERO,
            speed_multiplier: 1.0,
            debilitated: false,
            stealth: false,
            stealth_run: false,
            view_override: None,
        });
        viewer.overlay = Some(Box::new(MockOverlay {
            class: class.clone(),
            key_calls: overlay_keys,
            server: Some(blank_server()),
            prompt: prompt.clone(),
            use_ahead_calls: use_ahead_calls.clone(),
            hide_hud: hide_hud.clone(),
        }));
        viewer.playtest = Some(Box::new(MockPlaytest { counts: counts.clone() }));

        // 1. Out of combat (`wants_combat_hud == false`): vanilla HUD & target reticle visible,
        //    Redeemed interact prompt cleared to `None`, and LMB/RMB/MMB never leak into combat swings!
        viewer.step();
        assert!(!*hide_hud.borrow(), "Peaceful exploration must set hide_vanilla_hud=false");
        assert_eq!(
            counts.borrow().interact_prompts.last().cloned(),
            Some(None),
            "Peaceful exploration must clear Redeemed interact_prompt to None"
        );
        viewer.handle_mouse_button(MouseButton::Left, true);
        viewer.handle_mouse_button(MouseButton::Right, true);
        viewer.handle_mouse_button(MouseButton::Middle, true);
        assert!(
            counts.borrow().mouse_calls.is_empty(),
            "Peaceful exploration must NOT leak LMB/RMB/MMB to PlaytestHook::on_mouse_button"
        );
        assert!(viewer.look_raw, "RMB in peaceful exploration must drive native vanilla mouse look");
        viewer.handle_mouse_button(MouseButton::Right, false);
        assert!(!viewer.look_raw);

        // Even out of combat, opening the Redeemed Controls overlay (`menu_open == true`) receives LMB cleanly!
        counts.borrow_mut().menu_open = true;
        viewer.handle_mouse_button(MouseButton::Left, true);
        assert_eq!(counts.borrow().mouse_calls, vec![(MouseButton::Left, true)]);
        counts.borrow_mut().menu_open = false;
        counts.borrow_mut().mouse_calls.clear();

        // 2. Entering combat (`wants_combat_hud == true`): vanilla HUD hides, interact prompt restores,
        //    and unhandled LMB/RMB/MMB route cleanly to PlaytestHook!
        counts.borrow_mut().wants_combat_hud = true;
        viewer.step();
        assert!(*hide_hud.borrow(), "Active combat must set hide_vanilla_hud=true");
        assert_eq!(
            counts.borrow().interact_prompts.last().cloned(),
            Some(Some(("USE".to_string(), "Computer Console".to_string()))),
            "Active combat restores nearest_interact_prompt forwarding"
        );
        viewer.handle_mouse_button(MouseButton::Left, true);
        viewer.handle_mouse_button(MouseButton::Right, true);
        viewer.handle_mouse_button(MouseButton::Middle, true);
        assert_eq!(
            counts.borrow().mouse_calls,
            vec![
                (MouseButton::Left, true),
                (MouseButton::Right, true),
                (MouseButton::Middle, true),
            ]
        );

        // 3. Leaving combat (`wants_combat_hud == false` again): cleanly restores vanilla HUD & clears prompt!
        counts.borrow_mut().wants_combat_hud = false;
        viewer.step();
        assert!(!*hide_hud.borrow(), "Exiting combat restores hide_vanilla_hud=false");
        assert_eq!(counts.borrow().interact_prompts.last().cloned(), Some(None));
    }

    #[test]
    fn sim_party_snapshot_pc_in_sim_combat_detects_attacks_aggro_ignores_bash_and_clears_on_kill() {
        let mut server = blank_server();
        let pc_id = ObjectId(0x100);
        let ally_id = ObjectId(0x101);
        let droid1_id = ObjectId(0x201);
        let droid2_id = ObjectId(0x202);
        let locker_id = ObjectId(0x301);

        let mut pc = Creature::new(pc_id);
        pc.object.tag = b"PLAYER".to_vec();
        pc.party_member = 1;
        pc.stats.faction = 0;
        pc.object.max_hp = 38;
        pc.object.current_hp = 38;

        let mut ally = Creature::new(ally_id);
        ally.object.tag = b"p_atton".to_vec();
        ally.party_member = 1;
        ally.stats.faction = 0;
        ally.object.max_hp = 30;
        ally.object.current_hp = 30;

        let mut droid1 = Creature::new(droid1_id);
        droid1.object.tag = b"mining_droid_1".to_vec();
        droid1.stats.race = 5;
        droid1.stats.faction = 1;
        droid1.object.max_hp = 40;
        droid1.object.current_hp = 40;

        let mut droid2 = Creature::new(droid2_id);
        droid2.object.tag = b"mining_droid_2".to_vec();
        droid2.stats.race = 5;
        droid2.stats.faction = 1;
        droid2.object.max_hp = 40;
        droid2.object.current_hp = 40;

        let mut locker = tsl_world::Placeable::new(locker_id);
        locker.object.tag = b"locked_crate".to_vec();
        locker.locked = 1;

        server.party.controlled = Some(pc_id.0);
        server.party.creatures = vec![pc_id.0, ally_id.0];
        server.party.client_slots = vec![pc_id.0, ally_id.0];
        for c in [pc, ally, droid1, droid2] {
            add_test_creature(&mut server, c);
        }
        {
            let area = server.area.as_mut().unwrap();
            area.objects.insert(locker_id, tsl_sim::Thing::Placeable(Box::new(locker)));
            area.list.push(locker_id);
        }

        fn creature_mut(server: &mut tsl_sim::server::Server, id: ObjectId) -> &mut Creature {
            match server.area.as_mut().unwrap().objects.get_mut(&id).unwrap() {
                tsl_sim::Thing::Creature(c) => &mut c.data,
                _ => panic!("expected creature {id:?}"),
            }
        }

        let scene = Scene::blank();

        // 1. Unaggroed living hostiles in area -> peaceful exploration (`pc_in_sim_combat == false`).
        let snap = SimPartySnapshot::from_server(&server, &scene, None).expect("peaceful snap");
        assert_eq!(snap.hostiles.len(), 2);
        assert!(!snap.pc_in_sim_combat, "unaggroed hostiles must NOT trigger pc_in_sim_combat");

        // 2. Bashing a locked footlocker (non-creature target, even with IN_COMBAT=1) -> stays out of combat!
        {
            let c = creature_mut(&mut server, pc_id);
            c.combat_round.creature_fields.push((0x520, 1));
            c.combat_round.actions.push_back(tsl_world::round::RoundAction {
                target: locker_id.0,
                ..Default::default()
            });
        }
        let snap_bash = SimPartySnapshot::from_server(&server, &scene, None).expect("bash snap");
        assert!(!snap_bash.pc_in_sim_combat, "bashing a locked placeable/door must NOT trigger combat mode");

        // 3. Player clicks Attack on `droid1` via vanilla target reticle -> `pc_in_sim_combat == true`!
        {
            let c = creature_mut(&mut server, pc_id);
            c.combat_round.creature_fields.clear();
            c.combat_round.actions.clear();
            c.combat_round.actions.push_back(tsl_world::round::RoundAction {
                target: droid1_id.0,
                ..Default::default()
            });
        }
        let snap_atk = SimPartySnapshot::from_server(&server, &scene, None).expect("attack snap");
        assert!(snap_atk.pc_in_sim_combat, "PC attack action targeting living hostile must set pc_in_sim_combat=true");

        // 4. Clear PC actions; hostile `droid1` enters combat (`IN_COMBAT = 1`) -> `pc_in_sim_combat == true`!
        {
            creature_mut(&mut server, pc_id).combat_round.actions.clear();
            creature_mut(&mut server, droid1_id).combat_round.creature_fields.push((0x520, 1));
        }
        let snap_aggro = SimPartySnapshot::from_server(&server, &scene, None).expect("aggro snap");
        assert!(snap_aggro.pc_in_sim_combat, "hostile creature in IN_COMBAT against party must set pc_in_sim_combat=true");

        // 5. Once `droid1` dies (`current_hp = 0`), even though `droid2` is alive & unaggroed elsewhere -> `false`!
        {
            creature_mut(&mut server, droid1_id).object.current_hp = 0;
        }
        let snap_clear = SimPartySnapshot::from_server(&server, &scene, None).expect("post-kill snap");
        assert_eq!(snap_clear.hostiles.len(), 1);
        assert!(!snap_clear.pc_in_sim_combat, "slaying the engaged hostile clears pc_in_sim_combat even when other hostiles remain unaggroed");
    }

    #[test]
    fn sim_party_snapshot_captures_movement_rate_species_consumables_mines_and_mandalore_implant() {
        let mut server = blank_server();
        let exile_id = ObjectId(0x100);
        let droid_id = ObjectId(0x101);

        let mut exile = Creature::new(exile_id);
        exile.object.tag = b"PLAYER".to_vec();
        exile.party_member = 1;
        exile.stats.race = 6;
        exile.object.max_hp = 40;
        exile.object.current_hp = 40;

        let mut droid = Creature::new(droid_id);
        droid.object.tag = b"p_t3m4".to_vec();
        droid.party_member = 1;
        droid.stats.race = 5;
        droid.object.max_hp = 30;
        droid.object.current_hp = 30;

        let make_item = |id: u32, tag: &[u8], stack: u32| {
            let mut it = tsl_world::Item::new(ObjectId(id));
            it.object.tag = tag.to_vec();
            it.stack_size = stack;
            it
        };
        server.party.items = vec![
            make_item(0x501, b"g_i_adrnaline001", 2),
            make_item(0x502, b"g_i_medeqpmnt01", 3),
            make_item(0x503, b"g_i_medeqpmnt01", 2),
            make_item(0x504, b"g_i_medeqpmnt08", 1),
            make_item(0x505, b"g_i_medeqpmnt04", 4),
            make_item(0x506, b"g_i_trapkit001", 2),
            make_item(0x507, b"g_i_trapkit001", 3),
        ];

        server.party.controlled = Some(exile_id.0);
        server.party.creatures = vec![exile_id.0, droid_id.0];
        server.party.client_slots = vec![exile_id.0, droid_id.0];
        add_test_creature(&mut server, exile);
        add_test_creature(&mut server, droid);
        let scene = Scene::blank();

        // 1. Organic PC: normal speed 1.0, Medpacs/Antidotes first then Stimulants, zero droid repair kits,
        //    aggregated mines, and pc_mandalore_implant == 0 without feat 0xcb.
        let snap = SimPartySnapshot::from_server(&server, &scene, None).expect("organic snap");
        assert!((snap.pc_movement_rate - 1.0).abs() < 1e-4);
        assert_eq!(snap.pc_mandalore_implant, 0);
        let med_tags: Vec<(&str, &str, u32)> =
            snap.pc_medical_items.iter().map(|(r, _, ic, c)| (r.as_str(), ic.as_str(), *c)).collect();
        assert_eq!(
            med_tags,
            vec![
                ("g_i_medeqpmnt01", "ii_medeqpmnt_001", 5),
                ("g_i_medeqpmnt08", "ii_medeqpmnt_004", 1),
                ("g_i_adrnaline001", "ii_adrnaline_001", 2),
            ],
            "Organic PC must see medpacs/antidotes first, then stims, with authentic icon resrefs and zero droid repair kits"
        );
        let mine_tags: Vec<(&str, &str, u32)> =
            snap.pc_mine_items.iter().map(|(r, _, ic, c)| (r.as_str(), ic.as_str(), *c)).collect();
        assert_eq!(mine_tags, vec![("g_i_trapkit001", "ii_trapkit_001", 5)]);

        // 2. Force Speed (movement_rate = 1.5 / 2.0) + Mandalore feat 0xcb + CANDEROUS_CUR_IMPLANT = 3!
        if let Some(tsl_sim::Thing::Creature(c)) = server.area.as_mut().unwrap().objects.get_mut(&exile_id) {
            c.data.effect_fields.movement_rate = 2.0f32.to_bits();
            c.data.stats.rules.feats.push(0xcb);
        }
        if let Some(gname) = tsl_nwscript::commands::globals::name_arg(crate::hud_callbacks::IMPLANT_CURRENT) {
            server.globals.add_new(&gname, tsl_nwscript::commands::globals::KIND_NUMBER);
            assert!(server.globals.set(&gname, tsl_nwscript::commands::globals::Kind::Number, 3));
        }
        let snap_fast = SimPartySnapshot::from_server(&server, &scene, None).expect("fast mandalore snap");
        assert!((snap_fast.pc_movement_rate - 1.5).abs() < 1e-4, "Force Speed must clamp via speed_factor to 1.5");
        assert_eq!(snap_fast.pc_mandalore_implant, 3);

        // 3. Switch controlled PC to Droid (T3-M4): ONLY repair kits, zero organic medpacs/stims!
        server.party.controlled = Some(droid_id.0);
        let snap_droid = SimPartySnapshot::from_server(&server, &scene, None).expect("droid snap");
        assert!(snap_droid.pc_is_droid);
        let droid_meds: Vec<(&str, &str, u32)> =
            snap_droid.pc_medical_items.iter().map(|(r, _, ic, c)| (r.as_str(), ic.as_str(), *c)).collect();
        assert_eq!(
            droid_meds,
            vec![("g_i_medeqpmnt04", "ii_drdrepeqp_001", 4)],
            "Droid PC must see ONLY repair/construction kits with authentic droid repair icon resref"
        );
    }

    #[test]
    fn viewer_forwards_action_bar_bark_consumables_mines_implant_and_dpad() {
        struct BridgeOverlay {
            hide_hud: Rc<RefCell<bool>>,
            hide_action_bar: Rc<RefCell<bool>>,
            barks: Rc<RefCell<Vec<(String, f32)>>>,
            meds: Rc<RefCell<Vec<String>>>,
            mines: Rc<RefCell<Vec<String>>>,
            implants: Rc<RefCell<Vec<i8>>>,
        }
        impl Overlay for BridgeOverlay {
            fn set_hide_vanilla_hud(&mut self, hide: bool) {
                *self.hide_hud.borrow_mut() = hide;
            }
            fn set_hide_vanilla_action_bar(&mut self, hide: bool) {
                *self.hide_action_bar.borrow_mut() = hide;
            }
            fn show_bark(&mut self, text: &str, duration_s: f32) {
                self.barks.borrow_mut().push((text.to_string(), duration_s));
            }
            fn use_medical_item(&mut self, resref: &str) -> bool {
                self.meds.borrow_mut().push(resref.to_string());
                true
            }
            fn use_mine_item(&mut self, resref: &str) -> bool {
                self.mines.borrow_mut().push(resref.to_string());
                true
            }
            fn set_mandalore_implant(&mut self, implant_idx: i8) -> bool {
                self.implants.borrow_mut().push(implant_idx);
                true
            }
            fn frame(&mut self, _dt: f32, _scene: &mut Scene, _play: Option<&mut Play>, _paused: bool) -> Framed {
                Framed::default()
            }
            fn key(&mut self, _key: KeyCode, _pressed: bool, _scene: &Scene, _play: Option<&mut Play>) -> bool {
                false
            }
            fn mouse_move(&mut self, _x: f32, _y: f32, _window: (u32, u32)) {}
            fn mouse_button(&mut self, _down: bool, _scene: &Scene, _camera: &Camera, _play: Option<&mut Play>) -> bool {
                false
            }
            fn wheel(&mut self, _up: bool) {}
            fn travelled(&mut self, _module: &str, _scene: &Scene, _play: &Play) {}
            fn draw(&mut self, _device: &wgpu::Device, _queue: &wgpu::Queue, _target: &wgpu::TextureView, _format: wgpu::TextureFormat, _size: (u32, u32), _gamma: f32) {}
        }

        struct BridgeHook {
            hide_action_bar: bool,
            bark: Option<(String, f32)>,
            med: Option<String>,
            mine: Option<String>,
            implant: Option<i8>,
            seen_hats: Rc<RefCell<Vec<Option<u16>>>>,
        }
        impl PlaytestHook for BridgeHook {
            fn wants_combat_hud(&self) -> bool {
                false
            }
            fn wants_hide_vanilla_action_bar(&self) -> bool {
                self.hide_action_bar
            }
            fn take_bark_request(&mut self) -> Option<(String, f32)> {
                self.bark.take()
            }
            fn take_medpac_use_request(&mut self) -> Option<String> {
                self.med.take()
            }
            fn take_mine_use_request(&mut self) -> Option<String> {
                self.mine.take()
            }
            fn take_mandalore_implant_request(&mut self) -> Option<i8> {
                self.implant.take()
            }
            fn on_pad(
                &mut self,
                _pad_name: &str,
                _pad_ids: Option<(u16, u16)>,
                frame: Option<&crate::gamepad::PadFrame>,
                _scene: &mut Scene,
                _play: Option<&mut Play>,
            ) -> bool {
                if let Some(f) = frame {
                    self.seen_hats.borrow_mut().push(f.hat);
                }
                true
            }
        }

        let hide_hud = Rc::new(RefCell::new(true));
        let hide_action_bar = Rc::new(RefCell::new(false));
        let barks = Rc::new(RefCell::new(Vec::new()));
        let meds = Rc::new(RefCell::new(Vec::new()));
        let mines = Rc::new(RefCell::new(Vec::new()));
        let implants = Rc::new(RefCell::new(Vec::new()));
        let seen_hats = Rc::new(RefCell::new(Vec::new()));

        let mut viewer = Viewer::new(
            Scene::blank(),
            Camera::new(Vec3::ZERO, 0.0, 0.0),
            Options {
                width: 800,
                height: 600,
                samples: 1,
                fog: crate::gpu::FogMode::Off,
                gamma: 1.0,
                clear: [0.0; 3],
                glow: false,
                soft_shadows: false,
            },
            "bridge-test".into(),
        );
        viewer.overlay = Some(Box::new(BridgeOverlay {
            hide_hud: hide_hud.clone(),
            hide_action_bar: hide_action_bar.clone(),
            barks: barks.clone(),
            meds: meds.clone(),
            mines: mines.clone(),
            implants: implants.clone(),
        }));
        viewer.playtest = Some(Box::new(BridgeHook {
            hide_action_bar: true,
            bark: Some(("Stay sharp.".into(), 3.5)),
            med: Some("g_i_medeqpmnt01".into()),
            mine: Some("g_i_trapkit001".into()),
            implant: Some(2),
            seen_hats: seen_hats.clone(),
        }));
        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame {
            hat: Some(9000),
            ..Default::default()
        })));

        viewer.step();
        assert!(!*hide_hud.borrow(), "exploration keeps full vanilla HUD visible");
        assert!(*hide_action_bar.borrow(), "must forward wants_hide_vanilla_action_bar=true");
        assert_eq!(*barks.borrow(), vec![("Stay sharp.".to_string(), 3.5)]);
        assert_eq!(*meds.borrow(), vec!["g_i_medeqpmnt01".to_string()]);
        assert_eq!(*mines.borrow(), vec!["g_i_trapkit001".to_string()]);
        assert_eq!(*implants.borrow(), vec![2]);
        assert_eq!(
            *seen_hats.borrow(),
            vec![Some(9000)],
            "D-Pad hat must reach PlaytestHook::on_pad unswallowed in peaceful exploration!"
        );
    }

    #[test]
    fn viewer_live_action_classic_switching_via_overlay_toggle_and_f7_hotkey() {
        use std::cell::RefCell;
        use std::rc::Rc;

        struct LiveOverlay {
            class: Rc<RefCell<crate::gamepad::Class>>,
            pending_toggle: Rc<RefCell<Option<bool>>>,
            active_flag: Rc<RefCell<bool>>,
            hide_action_bar: Rc<RefCell<bool>>,
            companions_cleared: Rc<RefCell<usize>>,
            barks: Rc<RefCell<Vec<String>>>,
        }
        impl Overlay for LiveOverlay {
            fn input_class(&self) -> crate::gamepad::Class {
                *self.class.borrow()
            }
            fn frame(&mut self, _dt: f32, _scene: &mut Scene, _play: Option<&mut Play>, _paused: bool) -> crate::overlay::Framed {
                Default::default()
            }
            fn key(&mut self, _key: KeyCode, _pressed: bool, _scene: &Scene, _play: Option<&mut Play>) -> bool {
                false
            }
            fn mouse_move(&mut self, _x: f32, _y: f32, _window: (u32, u32)) {}
            fn mouse_button(&mut self, _down: bool, _scene: &Scene, _camera: &Camera, _play: Option<&mut Play>) -> bool {
                false
            }
            fn wheel(&mut self, _up: bool) {}
            fn travelled(&mut self, _module: &str, _scene: &Scene, _play: &Play) {}
            fn set_hide_vanilla_action_bar(&mut self, hide: bool) {
                *self.hide_action_bar.borrow_mut() = hide;
            }
            fn set_external_companions(&mut self, overrides: &[(u32, Vec3, f32)]) {
                if overrides.is_empty() {
                    *self.companions_cleared.borrow_mut() += 1;
                }
            }
            fn take_redeemed_combat_toggle(&mut self) -> Option<bool> {
                self.pending_toggle.borrow_mut().take()
            }
            fn set_redeemed_combat_active(&mut self, active: bool, _pack_available: bool) {
                *self.active_flag.borrow_mut() = active;
            }
            fn show_bark(&mut self, text: &str, _duration_s: f32) {
                self.barks.borrow_mut().push(text.to_string());
            }
            fn draw(&mut self, _d: &wgpu::Device, _q: &wgpu::Queue, _t: &wgpu::TextureView, _f: wgpu::TextureFormat, _s: (u32, u32), _g: f32) {}
        }

        struct LiveHook {
            enabled: Rc<RefCell<bool>>,
            bark: Option<(String, f32)>,
        }
        impl PlaytestHook for LiveHook {
            fn is_live_enabled(&self) -> bool {
                *self.enabled.borrow()
            }
            fn set_live_enabled(&mut self, enabled: bool, announce: bool, _scene: &mut Scene, _play: Option<&mut Play>) {
                *self.enabled.borrow_mut() = enabled;
                if announce {
                    self.bark = Some((
                        if enabled { "COMBAT MODE: REDEEMED (ACTION)" } else { "COMBAT MODE: CLASSIC (KOTOR II)" }.to_string(),
                        2.4,
                    ));
                }
            }
            fn wants_combat_hud(&self) -> bool {
                false
            }
            fn wants_hide_vanilla_action_bar(&self) -> bool {
                *self.enabled.borrow()
            }
            fn take_bark_request(&mut self) -> Option<(String, f32)> {
                self.bark.take()
            }
        }

        let class = Rc::new(RefCell::new(crate::gamepad::Class::Play));
        let pending_toggle = Rc::new(RefCell::new(None));
        let active_flag = Rc::new(RefCell::new(false));
        let hide_action_bar = Rc::new(RefCell::new(false));
        let companions_cleared = Rc::new(RefCell::new(0usize));
        let barks = Rc::new(RefCell::new(Vec::new()));
        let enabled = Rc::new(RefCell::new(false));
        let saved_prefs = Rc::new(RefCell::new(Vec::new()));
        let saved_prefs_cb = saved_prefs.clone();

        let mut viewer = Viewer::new(
            Scene::blank(),
            Camera::new(Vec3::ZERO, 0.0, 0.0),
            Options {
                width: 800,
                height: 600,
                samples: 1,
                fog: crate::gpu::FogMode::Off,
                gamma: 1.0,
                clear: [0.0; 3],
                glow: false,
                soft_shadows: false,
            },
            "live-switch-test".into(),
        );
        viewer.overlay = Some(Box::new(LiveOverlay {
            class: class.clone(),
            pending_toggle: pending_toggle.clone(),
            active_flag: active_flag.clone(),
            hide_action_bar: hide_action_bar.clone(),
            companions_cleared: companions_cleared.clone(),
            barks: barks.clone(),
        }));
        viewer.playtest = Some(Box::new(LiveHook { enabled: enabled.clone(), bark: None }));
        viewer.on_redeemed_toggle_save = Some(Box::new(move |on| saved_prefs_cb.borrow_mut().push(on)));

        // 1. Starts dormant in Classic mode: vanilla action bar visible.
        viewer.step();
        assert!(!*enabled.borrow());
        assert!(!*hide_action_bar.borrow());

        // 2. Toggle ON from In-Game Options -> Mods: switches to Action live + hides vanilla bar + bark toast.
        *pending_toggle.borrow_mut() = Some(true);
        viewer.step();
        assert!(*enabled.borrow());
        assert!(*active_flag.borrow());
        assert!(*hide_action_bar.borrow());
        assert_eq!(barks.borrow().last().map(String::as_str), Some("COMBAT MODE: REDEEMED (ACTION)"));

        // 3. F7 during Dialog/Gui is blocked cleanly (no toggle leak).
        *class.borrow_mut() = crate::gamepad::Class::Dialog;
        viewer.handle_key(KeyCode::F7, true, false, None);
        assert!(*enabled.borrow(), "F7 must not toggle during Dialog");
        assert!(saved_prefs.borrow().is_empty());

        // 4. F7 in Class::Play switches Action -> Classic live, restores vanilla bar, clears companions, persists pref!
        *class.borrow_mut() = crate::gamepad::Class::Play;
        viewer.handle_key(KeyCode::F7, true, false, None);
        assert!(!*enabled.borrow());
        assert!(!*active_flag.borrow());
        assert!(!*hide_action_bar.borrow());
        assert!(*companions_cleared.borrow() >= 1);
        assert_eq!(*saved_prefs.borrow(), vec![false]);
        assert_eq!(barks.borrow().last().map(String::as_str), Some("COMBAT MODE: CLASSIC (KOTOR II)"));

        // 5. Immediate F7 within 0.35 s debounce is ignored.
        viewer.handle_key(KeyCode::F7, true, false, None);
        assert!(!*enabled.borrow(), "debounce must ignore rapid double-tap");

        // 6. Mid-combat F7 swap always exits Free Camera (`play.driving == false`) & unpauses,
        //    `Tab` never strands an overlay player in Free Camera, and `Esc` recovers cleanly.
        viewer.play = Some(Play {
            player: PlayerController::new(Vec3::ZERO, 0.0),
            world: World::Server,
            walker: tsl_walkmesh::Walker::new(0, 0.35, 0.35, 1.7),
            instance: None,
            follow: FollowCamera::new(
                crate::follow::CameraStyle::default(),
                crate::follow::CameraOptions::default(),
                Vec3::ZERO,
                0.0,
                1.5,
            ),
            follow_input: FollowInput::default(),
            driving: false,
            doors: Vec::new(),
            travel: crate::player::Travel::default(),
            server_travel: true,
            route: None,
            route_detour: None,
            paths: tsl_sim::path::Paths::default(),
            waypoint: 0,
            motion: PlayMotion::default(),
            modes: crate::camera_view::ModeCameras::default(),
            party_formation: None,
            pose_override: false,
            shake_offset: Vec3::ZERO,
            speed_multiplier: 1.0,
            debilitated: false,
            stealth: false,
            stealth_run: false,
            view_override: None,
        });
        viewer.paused = true;
        viewer.live_switch_last = None;
        viewer.handle_key(KeyCode::F7, true, false, None);
        assert!(*enabled.borrow(), "F7 must switch back to Redeemed Action");
        assert!(viewer.play.as_ref().unwrap().driving, "F7 swap must restore play.driving = true");
        assert!(!viewer.paused, "F7 swap in Class::Play must clear stale combat pause");

        // Tab in overlay mode must never flip play.driving to false.
        viewer.handle_key(KeyCode::Tab, true, false, None);
        assert!(viewer.play.as_ref().unwrap().driving, "Tab must not toggle free cam during live overlay play");

        // If Free Camera is entered via F1, Esc or F8 always restores play.driving = true even in Classic.
        viewer.play.as_mut().unwrap().driving = false;
        viewer.handle_key(KeyCode::Escape, true, false, None);
        assert!(viewer.play.as_ref().unwrap().driving, "Escape must always exit Free Camera");
    }

    #[test]
    fn viewer_routes_action_bar_clicks_before_overlay_and_action_mouse_in_combat() {
        use std::cell::RefCell;
        use std::rc::Rc;

        struct ClickOverlay {
            overlay_clicks: Rc<RefCell<usize>>,
        }
        impl Overlay for ClickOverlay {
            fn input_class(&self) -> crate::gamepad::Class {
                crate::gamepad::Class::Play
            }
            fn frame(&mut self, _dt: f32, _scene: &mut Scene, _play: Option<&mut Play>, _paused: bool) -> crate::overlay::Framed {
                Default::default()
            }
            fn key(&mut self, _key: KeyCode, _pressed: bool, _scene: &Scene, _play: Option<&mut Play>) -> bool {
                false
            }
            fn mouse_move(&mut self, _x: f32, _y: f32, _window: (u32, u32)) {}
            fn mouse_button(&mut self, down: bool, _scene: &Scene, _camera: &Camera, _play: Option<&mut Play>) -> bool {
                if down {
                    *self.overlay_clicks.borrow_mut() += 1;
                }
                true
            }
            fn wheel(&mut self, _up: bool) {}
            fn travelled(&mut self, _module: &str, _scene: &Scene, _play: &Play) {}
            fn draw(&mut self, _device: &wgpu::Device, _queue: &wgpu::Queue, _target: &wgpu::TextureView, _format: wgpu::TextureFormat, _size: (u32, u32), _gamma: f32) {}
        }

        struct BarHook {
            hit_bar: Rc<RefCell<bool>>,
            action_mouse: Rc<RefCell<bool>>,
            bar_clicks: Rc<RefCell<usize>>,
            combat_clicks: Rc<RefCell<Vec<MouseButton>>>,
        }
        impl PlaytestHook for BarHook {
            fn wants_combat_hud(&self) -> bool {
                false
            }
            fn wants_hide_vanilla_action_bar(&self) -> bool {
                true
            }
            fn wants_action_mouse(&self) -> bool {
                *self.action_mouse.borrow()
            }
            fn handles_action_bar_click(&self) -> bool {
                true
            }
            fn on_action_bar_mouse_button(
                &mut self,
                _button: MouseButton,
                pressed: bool,
                _looking: bool,
                _scene: &mut Scene,
                _play: Option<&mut Play>,
            ) -> bool {
                if *self.hit_bar.borrow() {
                    if pressed {
                        *self.bar_clicks.borrow_mut() += 1;
                    }
                    true
                } else {
                    false
                }
            }
            fn on_mouse_button(
                &mut self,
                button: MouseButton,
                pressed: bool,
                _looking: bool,
                _scene: &mut Scene,
                _play: Option<&mut Play>,
            ) -> bool {
                if pressed {
                    self.combat_clicks.borrow_mut().push(button);
                }
                true
            }
        }

        let overlay_clicks = Rc::new(RefCell::new(0usize));
        let hit_bar = Rc::new(RefCell::new(true));
        let action_mouse = Rc::new(RefCell::new(false));
        let bar_clicks = Rc::new(RefCell::new(0usize));
        let combat_clicks = Rc::new(RefCell::new(Vec::new()));

        let mut viewer = Viewer::new(
            Scene::blank(),
            Camera::new(Vec3::ZERO, 0.0, 0.0),
            Options {
                width: 1280,
                height: 720,
                samples: 1,
                fog: crate::gpu::FogMode::Off,
                gamma: 1.0,
                clear: [0.0; 3],
                glow: false,
                soft_shadows: false,
            },
            "action-bar-click-test".into(),
        );
        viewer.overlay = Some(Box::new(ClickOverlay { overlay_clicks: overlay_clicks.clone() }));
        viewer.playtest = Some(Box::new(BarHook {
            hit_bar: hit_bar.clone(),
            action_mouse: action_mouse.clone(),
            bar_clicks: bar_clicks.clone(),
            combat_clicks: combat_clicks.clone(),
        }));

        // 1. Clicking on the bottom-left 8-slot bar is claimed BEFORE Overlay::mouse_button,
        //    even when wants_combat_hud() == false and out of combat!
        viewer.handle_mouse_button(MouseButton::Left, true);
        assert_eq!(*bar_clicks.borrow(), 1, "action bar click must reach PlaytestHook");
        assert_eq!(*overlay_clicks.borrow(), 0, "action bar click must NOT leak to Overlay");

        // 2. Clicking outside the bar while out of combat goes to Overlay (peaceful KOTOR II click).
        *hit_bar.borrow_mut() = false;
        viewer.handle_mouse_button(MouseButton::Left, true);
        assert_eq!(*overlay_clicks.borrow(), 1);
        assert!(combat_clicks.borrow().is_empty());

        // 3. In active combat (`wants_action_mouse == true`) even with `wants_combat_hud == false`,
        //    RMB / MMB reach PlaytestHook cleanly!
        *action_mouse.borrow_mut() = true;
        viewer.handle_mouse_button(MouseButton::Right, true);
        viewer.handle_mouse_button(MouseButton::Middle, true);
        assert_eq!(*combat_clicks.borrow(), vec![MouseButton::Right, MouseButton::Middle]);
    }

    #[test]
    fn grenade_extraction_and_viewer_consume_dispatch() {
        use std::cell::RefCell;
        use std::rc::Rc;

        // 1. `collect_party_consumables` extracts grenades (`base_item` 25..=34 / 97) with accurate icons & counts.
        let mut server = tsl_sim::server::Server::blank_for_test();
        let mut ion = tsl_world::Item::new(tsl_world::ObjectId(0x901));
        ion.object.tag = b"g_w_iongren01".to_vec();
        ion.base_item = 34;
        ion.stack_size = 3;
        let mut frag = tsl_world::Item::new(tsl_world::ObjectId(0x902));
        frag.object.tag = b"g_w_fraggren01".to_vec();
        frag.base_item = 25;
        frag.stack_size = 2;
        server.party.items.push(ion);
        server.party.items.push(frag);
        let pc = tsl_world::Creature::new(tsl_world::ObjectId(0x1));
        let (_meds, _mines, grenades) = collect_party_consumables(&server, &pc, false);
        assert_eq!(grenades.len(), 2);
        assert_eq!(grenades[0].0, "g_w_iongren01");
        assert_eq!(grenades[0].2, "iw_iongren_001");
        assert_eq!(grenades[0].3, 3);
        assert_eq!(grenades[1].0, "g_w_fraggren01");
        assert_eq!(grenades[1].2, "iw_fraggren_001");
        assert_eq!(grenades[1].3, 2);

        // 2. `Viewer::drain_playtest_requests` routes `take_grenade_use_request` -> `Overlay::consume_grenade_item`.
        struct GrenOverlay {
            consumed: Rc<RefCell<Vec<String>>>,
        }
        impl Overlay for GrenOverlay {
            fn frame(&mut self, _dt: f32, _scene: &mut Scene, _play: Option<&mut Play>, _paused: bool) -> crate::overlay::Framed {
                Default::default()
            }
            fn key(&mut self, _key: KeyCode, _pressed: bool, _scene: &Scene, _play: Option<&mut Play>) -> bool {
                false
            }
            fn mouse_move(&mut self, _x: f32, _y: f32, _window: (u32, u32)) {}
            fn mouse_button(&mut self, _down: bool, _scene: &Scene, _camera: &Camera, _play: Option<&mut Play>) -> bool {
                false
            }
            fn wheel(&mut self, _up: bool) {}
            fn travelled(&mut self, _module: &str, _scene: &Scene, _play: &Play) {}
            fn consume_grenade_item(&mut self, resref: &str) -> bool {
                self.consumed.borrow_mut().push(resref.to_string());
                true
            }
            fn draw(&mut self, _d: &wgpu::Device, _q: &wgpu::Queue, _t: &wgpu::TextureView, _f: wgpu::TextureFormat, _s: (u32, u32), _g: f32) {}
        }
        struct GrenHook {
            req: Option<String>,
        }
        impl PlaytestHook for GrenHook {
            fn wants_combat_hud(&self) -> bool {
                false
            }
            fn take_grenade_use_request(&mut self) -> Option<String> {
                self.req.take()
            }
        }
        let consumed = Rc::new(RefCell::new(Vec::new()));
        let mut viewer = Viewer::new(
            Scene::blank(),
            Camera::new(Vec3::ZERO, 0.0, 0.0),
            Options {
                width: 800,
                height: 600,
                samples: 1,
                fog: crate::gpu::FogMode::Off,
                gamma: 1.0,
                clear: [0.0; 3],
                glow: false,
                soft_shadows: false,
            },
            "grenade-dispatch-test".into(),
        );
        viewer.overlay = Some(Box::new(GrenOverlay { consumed: consumed.clone() }));
        viewer.playtest = Some(Box::new(GrenHook { req: Some("g_w_iongren01".to_string()) }));
        viewer.drain_playtest_requests();
        assert_eq!(*consumed.borrow(), vec!["g_w_iongren01".to_string()]);
    }

    #[test]
    fn controller_start_opens_original_menu_back_pauses_and_options_opens_redemption() {
        use std::cell::RefCell;
        use std::rc::Rc;

        struct MenuPadOverlay {
            keys: Rc<RefCell<Vec<KeyCode>>>,
            open_redemption: Rc<RefCell<bool>>,
        }
        impl Overlay for MenuPadOverlay {
            fn frame(&mut self, _dt: f32, _scene: &mut Scene, _play: Option<&mut Play>, _paused: bool) -> crate::overlay::Framed {
                Default::default()
            }
            fn key(&mut self, key: KeyCode, pressed: bool, _scene: &Scene, _play: Option<&mut Play>) -> bool {
                if pressed {
                    self.keys.borrow_mut().push(key);
                }
                key == KeyCode::Escape
            }
            fn mouse_move(&mut self, _x: f32, _y: f32, _window: (u32, u32)) {}
            fn mouse_button(&mut self, _down: bool, _scene: &Scene, _camera: &Camera, _play: Option<&mut Play>) -> bool {
                false
            }
            fn wheel(&mut self, _up: bool) {}
            fn travelled(&mut self, _module: &str, _scene: &Scene, _play: &Play) {}
            fn take_open_redemption_menu_request(&mut self) -> bool {
                std::mem::take(&mut *self.open_redemption.borrow_mut())
            }
            fn draw(&mut self, _d: &wgpu::Device, _q: &wgpu::Queue, _t: &wgpu::TextureView, _f: wgpu::TextureFormat, _s: (u32, u32), _g: f32) {}
        }

        struct MenuOpenHook {
            opened: Rc<RefCell<usize>>,
        }
        impl PlaytestHook for MenuOpenHook {
            fn is_live_enabled(&self) -> bool {
                false
            }
            fn wants_combat_hud(&self) -> bool {
                false
            }
            fn open_controls_menu(&mut self, _scene: &mut Scene, _play: Option<&mut Play>) {
                *self.opened.borrow_mut() += 1;
            }
        }

        let keys = Rc::new(RefCell::new(Vec::new()));
        let open_redemption = Rc::new(RefCell::new(false));
        let opened = Rc::new(RefCell::new(0usize));

        let mut viewer = Viewer::new(
            Scene::blank(),
            Camera::new(Vec3::ZERO, 0.0, 0.0),
            Options {
                width: 800,
                height: 600,
                samples: 1,
                fog: crate::gpu::FogMode::Off,
                gamma: 1.0,
                clear: [0.0; 3],
                glow: false,
                soft_shadows: false,
            },
            "pad-menu-pause-test".into(),
        );
        viewer.overlay = Some(Box::new(MenuPadOverlay {
            keys: keys.clone(),
            open_redemption: open_redemption.clone(),
        }));
        viewer.playtest = Some(Box::new(MenuOpenHook { opened: opened.clone() }));

        // 1. Controller START -> KeyCode::Escape (opens original KOTOR II Options menu), NOT Space pause!
        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame {
            buttons: 1 << crate::gamepad::button::START,
            ..Default::default()
        })));
        let _ = viewer.poll_pad();
        assert_eq!(*keys.borrow(), vec![KeyCode::Escape], "START must route to Escape (original KOTOR II menu)");
        assert!(!viewer.paused, "START must NOT pause");

        // Release Start
        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame::default())));
        let _ = viewer.poll_pad();
        keys.borrow_mut().clear();

        // 2. Controller BACK -> Spacebar Pause toggle (NOT Free Look!), and second BACK unpauses!
        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame {
            buttons: 1 << crate::gamepad::button::BACK,
            ..Default::default()
        })));
        let _ = viewer.poll_pad();
        assert!(viewer.paused, "BACK must toggle Pause ON");
        assert!(!viewer.is_freelook_active(), "BACK must NOT enter Free Look");

        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame::default())));
        let _ = viewer.poll_pad();

        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame {
            buttons: 1 << crate::gamepad::button::BACK,
            ..Default::default()
        })));
        let _ = viewer.poll_pad();
        assert!(!viewer.paused, "Second BACK press must cleanly unpause");

        // 3. In-Game Options -> Redemption request opens PlaytestHook::open_controls_menu even in Classic mode!
        *open_redemption.borrow_mut() = true;
        viewer.step();
        assert_eq!(*opened.borrow(), 1, "Options -> Redemption must open Redemption settings menu even in Classic mode");

        // 4. Holding LMB + RMB drives forward cleanly!
        viewer.handle_mouse_button(MouseButton::Right, true);
        viewer.handle_mouse_button(MouseButton::Left, true);
        assert!(viewer.looking && viewer.left_held);
        assert_eq!(crate::input::mouse_drive(0.0, viewer.looking, viewer.left_held), 1.0);
    }

    #[test]
    fn round9_rb_cycle_target_uses_direct_overlay_step_bypassing_hidden_hud_key_e() {
        use std::cell::RefCell;
        use std::rc::Rc;

        struct CycleOverlay {
            cycled: Rc<RefCell<Vec<bool>>>,
            key_calls: Rc<RefCell<Vec<KeyCode>>>,
        }
        impl Overlay for CycleOverlay {
            fn frame(&mut self, _dt: f32, _scene: &mut Scene, _play: Option<&mut Play>, _paused: bool) -> crate::overlay::Framed {
                Default::default()
            }
            fn key(&mut self, key: KeyCode, pressed: bool, _scene: &Scene, _play: Option<&mut Play>) -> bool {
                if pressed {
                    self.key_calls.borrow_mut().push(key);
                }
                // Simulate `hide_vanilla_hud == true` dropping `KeyCode::KeyE`!
                false
            }
            fn cycle_target_step(&mut self, next: bool, _play: &mut Play) -> bool {
                self.cycled.borrow_mut().push(next);
                true
            }
            fn mouse_move(&mut self, _x: f32, _y: f32, _window: (u32, u32)) {}
            fn mouse_button(&mut self, _down: bool, _scene: &Scene, _camera: &Camera, _play: Option<&mut Play>) -> bool {
                false
            }
            fn wheel(&mut self, _up: bool) {}
            fn travelled(&mut self, _module: &str, _scene: &Scene, _play: &Play) {}
            fn draw(&mut self, _d: &wgpu::Device, _q: &wgpu::Queue, _t: &wgpu::TextureView, _f: wgpu::TextureFormat, _s: (u32, u32), _g: f32) {}
        }

        struct CycleHook {
            req: Option<i8>,
        }
        impl PlaytestHook for CycleHook {
            fn take_cycle_target_request(&mut self) -> Option<i8> {
                self.req.take()
            }
            fn on_pad(
                &mut self,
                _pad_name: &str,
                _pad_ids: Option<(u16, u16)>,
                _frame: Option<&crate::gamepad::PadFrame>,
                _scene: &mut Scene,
                _play: Option<&mut Play>,
            ) -> bool {
                self.req.is_some()
            }
        }

        let cycled = Rc::new(RefCell::new(Vec::new()));
        let key_calls = Rc::new(RefCell::new(Vec::new()));
        let mut viewer = Viewer::new(
            Scene::blank(),
            Camera::new(Vec3::ZERO, 0.0, 0.0),
            Options {
                width: 800,
                height: 600,
                samples: 1,
                fog: crate::gpu::FogMode::Off,
                gamma: 1.0,
                clear: [0.0; 3],
                glow: false,
                soft_shadows: false,
            },
            "rb-cycle-direct-test".into(),
        );
        viewer.play = Some(Play {
            player: PlayerController::new(Vec3::ZERO, 0.0),
            world: World::Server,
            walker: tsl_walkmesh::Walker::new(0, 0.35, 0.35, 1.7),
            instance: None,
            follow: FollowCamera::new(
                crate::follow::CameraStyle::default(),
                crate::follow::CameraOptions::default(),
                Vec3::ZERO,
                0.0,
                1.5,
            ),
            follow_input: FollowInput::default(),
            driving: true,
            doors: Vec::new(),
            travel: crate::player::Travel::default(),
            server_travel: true,
            route: None,
            route_detour: None,
            paths: tsl_sim::path::Paths::default(),
            waypoint: 0,
            motion: PlayMotion::default(),
            modes: crate::camera_view::ModeCameras::default(),
            party_formation: None,
            pose_override: false,
            shake_offset: Vec3::ZERO,
            speed_multiplier: 1.0,
            debilitated: false,
            stealth: false,
            stealth_run: false,
            view_override: None,
        });
        viewer.overlay = Some(Box::new(CycleOverlay {
            cycled: cycled.clone(),
            key_calls: key_calls.clone(),
        }));
        viewer.playtest = Some(Box::new(CycleHook { req: Some(1) }));
        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame::default())));

        // 1. Playtest RB cycle request (+1) calls Overlay::cycle_target_step(true) directly.
        let _ = viewer.poll_pad();
        assert_eq!(
            *cycled.borrow(),
            vec![true],
            "RB cycle request must call Overlay::cycle_target_step(true) directly without being dropped by hidden-HUD KeyE!"
        );
        assert!(
            key_calls.borrow().is_empty(),
            "Direct cycle_target_step must not synthesize KeyCode::KeyE when handled"
        );

        // 2. Unconsumed exploration pass-through RB (`0xcd`) & LB (`0xcc`) also call cycle_target_step directly!
        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame {
            buttons: 1 << crate::gamepad::button::RIGHT_SHOULDER,
            ..Default::default()
        })));
        let _ = viewer.poll_pad();
        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame {
            buttons: 1 << crate::gamepad::button::LEFT_SHOULDER,
            ..Default::default()
        })));
        let _ = viewer.poll_pad();
        assert_eq!(
            *cycled.borrow(),
            vec![true, true, false],
            "Direct cycle_target_step must handle RB (+1) and LB (-1) cleanly even when hidden HUD drops KeyE"
        );
        assert!(key_calls.borrow().is_empty());
    }

    #[test]
    fn round9_select_present_mode_honors_unlimited_high_fps_60_and_30_presets() {
        use wgpu::PresentMode;
        let full = [PresentMode::Fifo, PresentMode::Mailbox, PresentMode::Immediate];
        let no_mailbox = [PresentMode::Fifo, PresentMode::Immediate];
        let fifo_only = [PresentMode::Fifo];

        // Unlimited (0) and high refresh (>60) prefer Mailbox -> Immediate -> AutoNoVsync even with vsync=true.
        for lim in [0u32, 120, 144] {
            assert_eq!(select_present_mode(&full, true, lim), PresentMode::Mailbox);
            assert_eq!(select_present_mode(&no_mailbox, true, lim), PresentMode::Immediate);
            assert_eq!(select_present_mode(&fifo_only, true, lim), PresentMode::AutoNoVsync);
        }
        // V-Sync OFF always unlocks even at 60.
        assert_eq!(select_present_mode(&full, false, 60), PresentMode::Mailbox);
        assert_eq!(select_present_mode(&no_mailbox, false, 60), PresentMode::Immediate);
        // 60 with V-Sync ON uses AutoVsync.
        assert_eq!(select_present_mode(&full, true, 60), PresentMode::AutoVsync);
        // 30 prefers unlocked Mailbox/Immediate/AutoNoVsync so the 30 fps pacer avoids VBlank judder.
        assert_eq!(select_present_mode(&full, true, 30), PresentMode::Mailbox);
        assert_eq!(select_present_mode(&no_mailbox, true, 30), PresentMode::Immediate);
        assert_eq!(select_present_mode(&fifo_only, true, 30), PresentMode::AutoVsync);
    }

    #[test]
    fn round9_frame_pacer_unlimited_is_zero_wait_and_capped_resets_after_hitch() {
        let t0 = Instant::now();
        // Unlimited (0): target duration None, plan_step None, pace() returns immediately.
        assert_eq!(FramePacer::target_frame_duration(0), None);
        let mut unlimited = FramePacer::new(0);
        assert_eq!(unlimited.plan_step(t0), None);
        unlimited.pace();

        // 60 FPS: 16.667 ms target.
        let target60 = FramePacer::target_frame_duration(60).expect("60 fps target");
        assert!((target60.as_secs_f64() - (1.0 / 60.0)).abs() < 1e-6);
        let mut pacer = FramePacer::new(60);
        // First frame seeds deadline with no wait.
        assert_eq!(pacer.plan_step(t0), None);
        // Second frame 5ms later waits ~11.667ms.
        let wait = pacer
            .plan_step(t0 + std::time::Duration::from_millis(5))
            .expect("second fast frame must pace");
        assert!((wait.as_secs_f64() - (1.0 / 60.0 - 0.005)).abs() < 1e-4);
        // After a 200ms loading hitch (> 2 * target), pacer resyncs cleanly with no catch-up burst.
        assert_eq!(pacer.plan_step(t0 + std::time::Duration::from_millis(250)), None);
        // Switching to Unlimited clears pacing immediately.
        pacer.set_limit(0);
        assert_eq!(pacer.plan_step(t0 + std::time::Duration::from_millis(251)), None);
    }

    #[test]
    fn pad_drive_step_normalizes_analog_walk_and_full_diagonal_run_cleanly() {
        use crate::gamepad::PadFrame;
        // Deadzone respected.
        let dead = pad_drive_step(&PadFrame { left: (0.10, 0.20), ..PadFrame::default() });
        assert_eq!(dead.drive, (0.0, 0.0));
        assert!(!dead.walk);

        // Straight gentle slow-walk (0.0, 0.35): unit vector + walk=true (never double-halved below 1 m/s!).
        let slow_fwd = pad_drive_step(&PadFrame { left: (0.0, 0.35), ..PadFrame::default() });
        assert!(slow_fwd.walk);
        assert!((slow_fwd.drive.0).abs() < 1e-5 && (slow_fwd.drive.1 - 1.0).abs() < 1e-5);

        // Gentle off-axis slow-walk (0.10, 0.45): exact radial unit direction + walk=true (zero square-deadzone snap!).
        let slow_diag = pad_drive_step(&PadFrame { left: (0.10, 0.45), ..PadFrame::default() });
        assert!(slow_diag.walk);
        let len = slow_diag.drive.0.hypot(slow_diag.drive.1);
        assert!((len - 1.0).abs() < 1e-5);
        assert!((slow_diag.drive.0 / slow_diag.drive.1 - (0.10 / 0.45)).abs() < 1e-4);

        // Full 45-degree diagonal stick push (~0.707, ~0.707): mag ~ 1.0 >= 0.75 -> RUN (`walk=false`)!
        let run_diag = pad_drive_step(&PadFrame { left: (0.707, 0.707), ..PadFrame::default() });
        assert!(!run_diag.walk, "full 45-deg diagonal stick must RUN, not falsely drop into slow-walk");
        assert!((run_diag.drive.0.hypot(run_diag.drive.1) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn viewer_blocks_all_party_switching_during_active_solo_ring_bout() {
        use std::cell::RefCell;
        use std::rc::Rc;

        struct RingOverlay {
            switches: Rc<RefCell<usize>>,
            keys: Rc<RefCell<Vec<KeyCode>>>,
            barks: Rc<RefCell<Vec<String>>>,
        }
        impl Overlay for RingOverlay {
            fn input_class(&self) -> crate::gamepad::Class {
                crate::gamepad::Class::Play
            }
            fn frame(&mut self, _dt: f32, _scene: &mut Scene, _play: Option<&mut Play>, _paused: bool) -> crate::overlay::Framed {
                Default::default()
            }
            fn key(&mut self, key: KeyCode, pressed: bool, _scene: &Scene, _play: Option<&mut Play>) -> bool {
                if pressed {
                    self.keys.borrow_mut().push(key);
                }
                true
            }
            fn mouse_move(&mut self, _x: f32, _y: f32, _window: (u32, u32)) {}
            fn mouse_button(&mut self, _down: bool, _scene: &Scene, _camera: &Camera, _play: Option<&mut Play>) -> bool {
                false
            }
            fn wheel(&mut self, _up: bool) {}
            fn travelled(&mut self, _module: &str, _scene: &Scene, _play: &Play) {}
            fn switch_party(&mut self, _forward: bool) -> bool {
                *self.switches.borrow_mut() += 1;
                true
            }
            fn show_bark(&mut self, text: &str, _duration_s: f32) {
                self.barks.borrow_mut().push(text.to_string());
            }
            fn draw(&mut self, _d: &wgpu::Device, _q: &wgpu::Queue, _t: &wgpu::TextureView, _f: wgpu::TextureFormat, _s: (u32, u32), _g: f32) {}
        }

        struct ConsumingHook {
            consume_pad: Rc<RefCell<bool>>,
        }
        impl PlaytestHook for ConsumingHook {
            fn on_pad(
                &mut self,
                _name: &str,
                _ids: Option<(u16, u16)>,
                _frame: Option<&crate::gamepad::PadFrame>,
                _scene: &mut Scene,
                _play: Option<&mut Play>,
            ) -> bool {
                *self.consume_pad.borrow()
            }
            fn allow_pad_party_switch(&self) -> bool {
                true
            }
        }

        let switches = Rc::new(RefCell::new(0usize));
        let keys = Rc::new(RefCell::new(Vec::new()));
        let barks = Rc::new(RefCell::new(Vec::new()));
        let consume_pad = Rc::new(RefCell::new(false));

        let mut viewer = Viewer::new(
            Scene::blank(),
            Camera::new(Vec3::ZERO, 0.0, 0.0),
            Options {
                width: 800,
                height: 600,
                samples: 1,
                fog: crate::gpu::FogMode::Off,
                gamma: 1.0,
                clear: [0.0; 3],
                glow: false,
                soft_shadows: false,
            },
            "ring-party-lock-test".into(),
        );
        viewer.overlay = Some(Box::new(RingOverlay {
            switches: switches.clone(),
            keys: keys.clone(),
            barks: barks.clone(),
        }));
        viewer.playtest = Some(Box::new(ConsumingHook { consume_pad: consume_pad.clone() }));
        viewer.last_sim_snap = Some(SimPartySnapshot {
            solo_ring_bout: true,
            unarmed_ring_bout: true,
            ..Default::default()
        });

        // 1. Keyboard Tab during active solo ring bout MUST NOT reach overlay `o.key(Tab)`.
        viewer.handle_key(KeyCode::Tab, true, false, None);
        assert!(keys.borrow().is_empty(), "Tab must be blocked during active solo ring bout");
        assert_eq!(barks.borrow().last().map(String::as_str), Some("1V1 RING BOUT -- PARTY SWITCH LOCKED!"));

        // 2. Classic mode (`consumed == false`): Gamepad X (0x29) MUST NOT call `switch_party`!
        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame {
            buttons: 1 << crate::gamepad::button::X,
            ..Default::default()
        })));
        let _ = viewer.poll_pad();
        assert_eq!(*switches.borrow(), 0, "Gamepad X (0x29) must NOT switch party during active ring bout");
        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame::default())));
        let _ = viewer.poll_pad();

        // 3. Classic mode (`consumed == false`): Gamepad RT MUST NOT call `switch_party`!
        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame {
            triggers: (0.0, 1.0),
            ..Default::default()
        })));
        let _ = viewer.poll_pad();
        assert_eq!(*switches.borrow(), 0, "Classic RT must NOT switch party during active ring bout");
        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame::default())));
        let _ = viewer.poll_pad();

        // 4. Redeemed mode (`consumed == true`): Gamepad RT MUST NOT call `switch_party`!
        *consume_pad.borrow_mut() = true;
        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame {
            triggers: (0.0, 1.0),
            ..Default::default()
        })));
        let _ = viewer.poll_pad();
        assert_eq!(*switches.borrow(), 0, "Redeemed RT must NOT switch party during active ring bout");
        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame::default())));
        let _ = viewer.poll_pad();

        // 5. Once the ring bout ends, Tab & RT party switching work normally again!
        viewer.last_sim_snap = Some(SimPartySnapshot {
            solo_ring_bout: false,
            unarmed_ring_bout: false,
            ..Default::default()
        });
        viewer.handle_key(KeyCode::Tab, true, false, None);
        assert_eq!(*keys.borrow(), vec![KeyCode::Tab], "Tab resumes normally after ring bout");
        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame {
            triggers: (0.0, 1.0),
            ..Default::default()
        })));
        let _ = viewer.poll_pad();
        assert_eq!(*switches.borrow(), 1, "RT party switch resumes normally after ring bout");
    }

    #[test]
    fn hot_reload_defers_when_playtest_wants_ui_capture_and_flushes_pending_items_and_kills() {
        use std::cell::RefCell;
        use std::rc::Rc;

        struct HotReloadMockOverlay {
            medpacs: Rc<RefCell<Vec<String>>>,
            mines: Rc<RefCell<Vec<String>>>,
            kills: Rc<RefCell<Vec<u32>>>,
            vitals: Rc<RefCell<Vec<(u32, i16, i16)>>>,
        }
        impl Overlay for HotReloadMockOverlay {
            fn frame(&mut self, _dt: f32, _scene: &mut Scene, _play: Option<&mut Play>, _paused: bool) -> Framed {
                Framed::default()
            }
            fn key(&mut self, _key: KeyCode, _pressed: bool, _scene: &Scene, _play: Option<&mut Play>) -> bool {
                false
            }
            fn mouse_move(&mut self, _x: f32, _y: f32, _window: (u32, u32)) {}
            fn mouse_button(&mut self, _down: bool, _scene: &Scene, _camera: &Camera, _play: Option<&mut Play>) -> bool {
                false
            }
            fn wheel(&mut self, _up: bool) {}
            fn travelled(&mut self, _module: &str, _scene: &Scene, _play: &Play) {}
            fn draw(&mut self, _device: &wgpu::Device, _queue: &wgpu::Queue, _target: &wgpu::TextureView, _format: wgpu::TextureFormat, _size: (u32, u32), _gamma: f32) {}
            fn use_medical_item(&mut self, resref: &str) -> bool {
                self.medpacs.borrow_mut().push(resref.to_string());
                true
            }
            fn use_mine_item(&mut self, resref: &str) -> bool {
                self.mines.borrow_mut().push(resref.to_string());
                true
            }
            fn kill_sim_creature(&mut self, id: u32, _scene: &mut Scene) {
                self.kills.borrow_mut().push(id);
            }
            fn sync_pc_vitals(&mut self, sim_id: u32, hp: i16, fp: i16) {
                self.vitals.borrow_mut().push((sim_id, hp, fp));
            }
        }

        struct HotReloadMockPlaytest {
            menu: bool,
            sticks: bool,
            medpac: Option<String>,
            mine: Option<String>,
            kills: Vec<u32>,
            vitals: Option<(u32, i16, i16)>,
        }
        impl PlaytestHook for HotReloadMockPlaytest {
            fn is_live_enabled(&self) -> bool {
                true
            }
            fn menu_open(&self) -> bool {
                self.menu
            }
            fn captures_sticks(&self) -> bool {
                self.sticks
            }
            fn take_medpac_use_request(&mut self) -> Option<String> {
                self.medpac.take()
            }
            fn take_mine_use_request(&mut self) -> Option<String> {
                self.mine.take()
            }
            fn take_sim_kills(&mut self) -> Vec<u32> {
                std::mem::take(&mut self.kills)
            }
            fn take_sim_vitals_sync(&mut self) -> Option<(u32, i16, i16)> {
                self.vitals.take()
            }
            fn draw(&mut self, _device: &wgpu::Device, _queue: &wgpu::Queue, _target: &wgpu::TextureView, _format: wgpu::TextureFormat, _size: (u32, u32), _gamma: f32, _camera: &Camera) {}
        }

        let pt_menu = HotReloadMockPlaytest { menu: true, sticks: false, medpac: None, mine: None, kills: Vec::new(), vitals: None };
        assert!(pt_menu.wants_ui_capture(), "menu_open must trigger wants_ui_capture");
        assert_eq!(
            hot_reload_viewer_defer_reason(false, false, false, false, false, false, pt_menu.wants_ui_capture(), false),
            Some("redeemed overlay or wheel active")
        );

        let pt_wheel = HotReloadMockPlaytest { menu: false, sticks: true, medpac: None, mine: None, kills: Vec::new(), vitals: None };
        assert!(pt_wheel.wants_ui_capture(), "radial wheel captures_sticks must trigger wants_ui_capture");
        assert_eq!(
            hot_reload_viewer_defer_reason(false, false, false, false, false, false, pt_wheel.wants_ui_capture(), false),
            Some("redeemed overlay or wheel active")
        );
        assert_eq!(
            hot_reload_viewer_defer_reason(false, false, false, false, false, false, false, false),
            None
        );

        let medpacs = Rc::new(RefCell::new(Vec::new()));
        let mines = Rc::new(RefCell::new(Vec::new()));
        let kills = Rc::new(RefCell::new(Vec::new()));
        let vitals = Rc::new(RefCell::new(Vec::new()));
        let mut viewer = Viewer::new(
            Scene::blank(),
            Camera::new(Vec3::ZERO, 0.0, 0.0),
            Options {
                width: 1280,
                height: 720,
                samples: 1,
                fog: crate::gpu::FogMode::Off,
                gamma: 1.0,
                clear: [0.0; 3],
                glow: false,
                soft_shadows: false,
            },
            "hot-reload-flush-test".into(),
        );
        viewer.overlay = Some(Box::new(HotReloadMockOverlay {
            medpacs: medpacs.clone(),
            mines: mines.clone(),
            kills: kills.clone(),
            vitals: vitals.clone(),
        }));
        viewer.playtest = Some(Box::new(HotReloadMockPlaytest {
            menu: false,
            sticks: false,
            medpac: Some("g_i_medeqpmnt01".into()),
            mine: Some("g_i_trapkit001".into()),
            kills: vec![42, 99],
            vitals: Some((7, 88, 64)),
        }));

        viewer.flush_playtest_before_hot_reload();
        assert_eq!(*medpacs.borrow(), vec!["g_i_medeqpmnt01".to_string()]);
        assert_eq!(*mines.borrow(), vec!["g_i_trapkit001".to_string()]);
        assert_eq!(*kills.borrow(), vec![42, 99]);
        assert_eq!(*vitals.borrow(), vec![(7, 88, 64)]);
    }

    #[test]
    fn sim_heal_triggers_immediate_snapshot_before_fp_regen_writeback_can_clobber_it() {
        let mut server = blank_server();
        let pc_id = 0x101u32;
        let atton_id = 0x102u32;
        let mut pc = Creature::new(ObjectId(pc_id));
        pc.stats.is_pc = 1;
        pc.party_member = 1;
        pc.object.max_hp = 60;
        pc.object.current_hp = 20;
        pc.stats.force_points = 50;
        pc.stats.rules.current_force_points = 10;

        let mut atton = Creature::new(ObjectId(atton_id));
        atton.party_member = 1;
        atton.object.max_hp = 40;
        atton.object.current_hp = 10;

        server.party.creatures = vec![pc_id, atton_id];
        server.party.client_slots = vec![pc_id, atton_id];
        server.party.controlled = Some(pc_id);
        for c in [pc, atton] {
            add_test_creature(&mut server, c);
        }

        let scene = Scene::blank();
        let mut snap = SimPartySnapshot::from_server_with(&server, &scene, Some(0), None, |id| match id {
            0x102 => Some(1),
            _ => None,
        })
        .expect("snapshot built");
        assert_eq!((snap.current_hp, snap.current_fp), (20, 10));
        assert_eq!(snap.companions.len(), 1);
        assert_eq!(snap.companions[0].current_hp, 10);

        // 1. Steady state: PC & companion HP match last_snap -> NO redundant re-snapshot!
        assert!(
            !sim_snapshot_needs_immediate_sync(&server, Some(&snap)),
            "Idle frame with unchanged HP must not trigger immediate re-snapshot"
        );

        // 2. Medical droid EffectHeal raises PC HP 20 -> 35 in tsl-sim mid-interval:
        //    MUST trigger immediate same-frame snapshot so Redeemed adopts 35 HP BEFORE FP regen
        //    sets sim_vitals_dirty and flushes sync_pc_vitals!
        if let Some(tsl_sim::area::Thing::Creature(c)) = server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc_id)) {
            c.data.object.current_hp = 35;
        }
        assert!(
            sim_snapshot_needs_immediate_sync(&server, Some(&snap)),
            "tsl-sim EffectHeal on controlled PC MUST trigger immediate same-frame snapshot"
        );
        snap.current_hp = 35;
        assert!(!sim_snapshot_needs_immediate_sync(&server, Some(&snap)));

        // 3. Redeemed writeback (e.g. taking -5 damage + +1 FP regen -> 30 HP / 11 FP) kept in
        //    lockstep via `sync_snap_vitals_from_server`: no spurious re-snapshot on idle next frame!
        if let Some(tsl_sim::area::Thing::Creature(c)) = server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc_id)) {
            c.data.object.current_hp = 30;
            c.data.stats.rules.current_force_points = 11;
        }
        sync_snap_vitals_from_server(Some(&mut snap), Some(&server), pc_id);
        assert_eq!((snap.current_hp, snap.current_fp), (30, 11));
        assert!(
            !sim_snapshot_needs_immediate_sync(&server, Some(&snap)),
            "Post-writeback lockstep must not trigger spurious re-snapshot on idle frame"
        );

        // 4. Medical droid EffectHeal raises companion Atton HP 10 -> 20 in tsl-sim:
        //    MUST also trigger immediate same-frame snapshot for HUD & companion_brains!
        if let Some(tsl_sim::area::Thing::Creature(c)) = server.area.as_mut().unwrap().objects.get_mut(&ObjectId(atton_id)) {
            c.data.object.current_hp = 20;
        }
        assert!(
            sim_snapshot_needs_immediate_sync(&server, Some(&snap)),
            "tsl-sim EffectHeal on party companion MUST trigger immediate same-frame snapshot"
        );
        snap.companions[0].current_hp = 20;
        assert!(!sim_snapshot_needs_immediate_sync(&server, Some(&snap)));

        // 5. Switching controlled PC to Atton triggers immediate snapshot even if HP didn't move.
        server.party.controlled = Some(atton_id);
        assert!(
            sim_snapshot_needs_immediate_sync(&server, Some(&snap)),
            "Controlled party switch MUST trigger immediate snapshot"
        );
    }

    #[test]
    fn left_to_menu_flag_resets_cleanly_between_in_process_sessions() {
        reset_left_to_menu();
        assert!(!left_to_menu());
        LEFT_TO_MENU.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(left_to_menu());
        reset_left_to_menu();
        assert!(!left_to_menu());
    }

    #[test]
    fn sim_party_snapshot_applies_earned_proximity_balance_cha_bonus() {
        use tsl_nwscript::commands::globals as nw_globals;
        use tsl_world::Creature;

        let mut server = tsl_sim::server::Server::blank_for_test();
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let wm = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = tsl_sim::area::Area::new(tsl_world::Area::new(tsl_world::ObjectId(1)), wm);
        let pc_id = tsl_world::ObjectId(0x10);
        let mut pc = Creature::new(pc_id);
        pc.object.tag = b"PLAYER".to_vec();
        pc.player_created = 1;
        pc.stats.is_pc = 1;
        pc.party_member = 1;
        pc.stats.abilities = [12, 12, 12, 12, 12, 14];
        pc.stats.good_evil = 50;
        pc.object.max_hp = 100;
        pc.object.current_hp = 100;
        area.objects.insert(
            pc_id,
            tsl_sim::Thing::Creature(Box::new(tsl_sim::Creature {
                data: pc,
                pathfind: tsl_walkmesh::Walker::new(pc_id.0, 0.4, 0.5, 1.8),
            })),
        );
        area.add_to_list(pc_id);
        server.area = Some(area);
        server.party.controlled = Some(pc_id.0);
        server.party.creatures = vec![pc_id.0];
        server.party.client_slots = vec![pc_id.0];

        let scene = Scene::blank();

        // 0 earned alignment activity -> zero free early-game CHA bonus even at dead center 50.
        let snap0 = SimPartySnapshot::from_server(&server, &scene, None).expect("snap0");
        assert_eq!(snap0.abilities[5], 14);
        assert!(!snap0.pc_balance_cha_preapplied);

        // Grant >= 50 earned alignment activity via PR_UNDIVIDED_PTS (7 * 8 = 56 >= 50).
        let _ = nw_globals::add(&mut server.globals, b"PR_UNDIVIDED_PTS", nw_globals::KIND_NUMBER);
        let _ = nw_globals::set_value_number(&mut server.globals, b"PR_UNDIVIDED_PTS", 7);

        // Dead center 50 (CenterMastery): +3 CHA.
        let snap3 = SimPartySnapshot::from_server(&server, &scene, None).expect("snap3");
        assert_eq!(snap3.abilities[5], 17);
        assert!(snap3.pc_balance_cha_preapplied);

        // InnerEquilibrium (56): +2 CHA.
        if let Some(tsl_sim::Thing::Creature(c)) = server.area.as_mut().unwrap().objects.get_mut(&pc_id) {
            c.data.stats.good_evil = 56;
        }
        let snap2 = SimPartySnapshot::from_server(&server, &scene, None).expect("snap2");
        assert_eq!(snap2.abilities[5], 16);
        assert!(snap2.pc_balance_cha_preapplied);

        // OuterEquilibrium (59): +1 CHA.
        if let Some(tsl_sim::Thing::Creature(c)) = server.area.as_mut().unwrap().objects.get_mut(&pc_id) {
            c.data.stats.good_evil = 59;
        }
        let snap1 = SimPartySnapshot::from_server(&server, &scene, None).expect("snap1");
        assert_eq!(snap1.abilities[5], 15);
        assert!(snap1.pc_balance_cha_preapplied);

        // Outside tight 40..=60 window (75): +0 CHA.
        if let Some(tsl_sim::Thing::Creature(c)) = server.area.as_mut().unwrap().objects.get_mut(&pc_id) {
            c.data.stats.good_evil = 75;
        }
        let snap_out = SimPartySnapshot::from_server(&server, &scene, None).expect("snap_out");
        assert_eq!(snap_out.abilities[5], 14);
        assert!(!snap_out.pc_balance_cha_preapplied);
    }

    #[test]
    fn viewer_routes_overlay_pad_frame_before_gui_keys_and_syncs_floating_damage_numbers() {
        use std::cell::RefCell;
        use std::rc::Rc;

        struct NativePadOverlay {
            consume_pad: Rc<RefCell<bool>>,
            floating_enabled: Rc<RefCell<bool>>,
            pad_calls: Rc<RefCell<Vec<(u32, f32)>>>,
            keys: Rc<RefCell<Vec<KeyCode>>>,
        }
        impl crate::overlay::Overlay for NativePadOverlay {
            fn frame(&mut self, _dt: f32, _scene: &mut Scene, _play: Option<&mut Play>, _paused: bool) -> crate::overlay::Framed {
                crate::overlay::Framed::default()
            }
            fn mouse_move(&mut self, _x: f32, _y: f32, _window: (u32, u32)) {}
            fn mouse_button(&mut self, _down: bool, _scene: &Scene, _camera: &Camera, _play: Option<&mut Play>) -> bool {
                false
            }
            fn wheel(&mut self, _up: bool) {}
            fn travelled(&mut self, _module: &str, _scene: &Scene, _play: &Play) {}
            fn input_class(&self) -> crate::gamepad::Class {
                crate::gamepad::Class::Gui
            }
            fn pad_frame(&mut self, _prev: &crate::gamepad::PadFrame, cur: &crate::gamepad::PadFrame, dt: f32) -> bool {
                if *self.consume_pad.borrow() {
                    self.pad_calls.borrow_mut().push((cur.buttons, dt));
                    true
                } else {
                    false
                }
            }
            fn floating_damage_numbers_enabled(&self) -> bool {
                *self.floating_enabled.borrow()
            }
            fn key(&mut self, key: KeyCode, pressed: bool, _scene: &Scene, _play: Option<&mut Play>) -> bool {
                if pressed {
                    self.keys.borrow_mut().push(key);
                }
                true
            }
            fn draw(&mut self, _device: &wgpu::Device, _queue: &wgpu::Queue, _target: &wgpu::TextureView, _format: wgpu::TextureFormat, _size: (u32, u32), _gamma: f32) {}
        }

        struct DmgGatePlaytest {
            synced: Rc<RefCell<Vec<bool>>>,
        }
        impl PlaytestHook for DmgGatePlaytest {
            fn set_floating_damage_numbers_enabled(&mut self, enabled: bool) {
                self.synced.borrow_mut().push(enabled);
            }
            fn draw(&mut self, _device: &wgpu::Device, _queue: &wgpu::Queue, _target: &wgpu::TextureView, _format: wgpu::TextureFormat, _size: (u32, u32), _gamma: f32, _camera: &Camera) {}
        }

        let consume_pad = Rc::new(RefCell::new(true));
        let floating_enabled = Rc::new(RefCell::new(true));
        let pad_calls = Rc::new(RefCell::new(Vec::new()));
        let keys = Rc::new(RefCell::new(Vec::new()));
        let synced = Rc::new(RefCell::new(Vec::new()));

        let mut viewer = Viewer::new(
            Scene::blank(),
            Camera::new(Vec3::ZERO, 0.0, 0.0),
            Options {
                width: 1280,
                height: 720,
                samples: 1,
                fog: crate::gpu::FogMode::Off,
                gamma: 1.0,
                clear: [0.0; 3],
                glow: false,
                soft_shadows: false,
            },
            "pad-frame-and-dmg-gate-test".into(),
        );
        viewer.overlay = Some(Box::new(NativePadOverlay {
            consume_pad: consume_pad.clone(),
            floating_enabled: floating_enabled.clone(),
            pad_calls: pad_calls.clone(),
            keys: keys.clone(),
        }));
        viewer.playtest = Some(Box::new(DmgGatePlaytest { synced: synced.clone() }));

        // 1. Floating Damage Numbers toggle syncs live from Overlay into PlaytestHook.
        viewer.sync_overlay_hud_flags();
        *floating_enabled.borrow_mut() = false;
        viewer.sync_overlay_hud_flags();
        *floating_enabled.borrow_mut() = true;
        viewer.sync_overlay_hud_flags();
        assert_eq!(*synced.borrow(), vec![true, false, true]);

        // 2. When Overlay::pad_frame consumes START in Class::Gui, NO Escape key is synthesized!
        viewer.pad = Some(Box::new(crate::gamepad::FakePad::holding(crate::gamepad::PadFrame {
            buttons: 1 << crate::gamepad::button::START,
            right: (0.75, -0.25),
            ..Default::default()
        })));
        let _ = viewer.poll_pad_dt(0.02);
        assert_eq!(pad_calls.borrow().len(), 1);
        assert_eq!(pad_calls.borrow()[0].0, 1 << crate::gamepad::button::START);
        assert!((pad_calls.borrow()[0].1 - 0.02).abs() < 1e-6);
        assert!(
            keys.borrow().is_empty(),
            "native pad_frame modal must skip Class::Gui START->Escape synthesis: {:?}",
            *keys.borrow()
        );
    }

    #[test]
    fn drop2_snapshot_extracts_exact_slot02_armor_mask_combo_globals_and_companion_support_ai() {
        use tsl_sim::server::Server;
        use tsl_sim::Thing;
        use tsl_world::{Creature, Item, ObjectId};

        let mut server = Server::blank_for_test();
        let masks = tsl_walkmesh::MaterialMasks {
            walkable: 0,
            walk_check: 0,
            line_of_sight: 0,
            all: 0,
        };
        let wm = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = tsl_sim::area::Area::new(tsl_world::Area::new(ObjectId(1)), wm);
        let pc_id = 100u32;
        let kreia_id = 101u32;

        let mut pc = Creature::new(ObjectId(pc_id));
        pc.object.tag = b"exile".to_vec();
        pc.player_created = 1;
        pc.stats.is_pc = 1;
        pc.object.current_hp = 80;
        pc.object.max_hp = 80;
        pc.party_member = 1;
        // Equip Peragus Miner Uniform (`base_item == 103`, `ItemType == 38`) in slot `0x02`
        // alongside high WIS/Battle Precognition AC -- MUST yield `pc_armor_item_mask == 0`!
        let mut miner_uniform = Item::new(ObjectId(500));
        miner_uniform.base_item = 103;
        pc.equipment.push((0x02, miner_uniform));

        let mut kreia = Creature::new(ObjectId(kreia_id));
        kreia.object.tag = b"kreia".to_vec();
        kreia.object.current_hp = 90;
        kreia.object.max_hp = 90;
        kreia.party_member = 1;
        kreia.stats.ai_state = u16::from(crate::jedi_support_ai::NPC_AISTYLE_PARTY_SUPPORT);
        kreia.stats.rules.current_force_points = 110;
        kreia.stats.force_points = 120;
        kreia.stats.good_evil = 50;
        kreia.stats.rules.class_count = 1;
        kreia.stats.rules.classes[0].class = 4; // Jedi Consular
        kreia.stats.rules.classes[0].level = 8;
        kreia.stats.rules.classes[0].known[0] = vec![28, 36, 37, 43]; // Heal, Master Valor, Master Speed, Lightning

        area.objects.insert(
            ObjectId(pc_id),
            Thing::Creature(Box::new(tsl_sim::Creature {
                data: pc,
                pathfind: tsl_walkmesh::Walker::new(pc_id, 0.4, 0.5, 1.8),
            })),
        );
        area.add_to_list(ObjectId(pc_id));
        area.objects.insert(
            ObjectId(kreia_id),
            Thing::Creature(Box::new(tsl_sim::Creature {
                data: kreia,
                pathfind: tsl_walkmesh::Walker::new(kreia_id, 0.4, 0.5, 1.8),
            })),
        );
        area.add_to_list(ObjectId(kreia_id));
        server.area = Some(area);
        server.party.creatures = vec![pc_id, kreia_id];
        server.party.controlled = Some(pc_id);
        server.party.client_slots = vec![pc_id, kreia_id];

        // Persist a custom Combo Builder loadout into `server.globals` (`PR_CMB_*`).
        let cat = crate::combo_hitbox_preview::MoveCatalog::from_catalog_and_toml(None, None);
        let mut saved_loadout = crate::gui_combo_builder::ComboLoadout::default_for(
            &cat,
            &crate::combo_hitbox_preview::CombatUnlockFlags::all_unlocked(),
        );
        saved_loadout
            .chain_mut(crate::combo_hitbox_preview::ComboStyleCategory::SingleBlade)
            .slots[0] = Some("rk_ls_l2".to_string());
        assert!(crate::gui_combo_builder::save_combo_loadout_to_globals(
            &mut server.globals,
            &saved_loadout,
            &cat
        ));

        let scene = Scene::blank();
        let snap1 = SimPartySnapshot::from_server(&server, &scene, None).expect("snapshot 1");
        assert_eq!(
            snap1.pc_armor_item_mask, 0,
            "Peragus Miner Uniform (base_item 103) must NEVER set an armor restriction mask!"
        );
        assert_eq!(
            snap1.custom_combo_loadout.as_ref().and_then(|l| {
                l.chain(crate::combo_hitbox_preview::ComboStyleCategory::SingleBlade).slots[0]
                    .as_deref()
            }),
            Some("rk_ls_l2"),
            "Saved PR_CMB_* loadout must hydrate live into SimPartySnapshot!"
        );
        assert_eq!(snap1.companions.len(), 1);
        assert_eq!(snap1.companions[0].ai_state, 13);
        assert_eq!(snap1.companions[0].known_powers, vec![28, 36, 37, 43]);
        assert_eq!(snap1.companions[0].max_fp, 120);
        assert!(!snap1.companions[0].armor_restricts_force);

        // Swap PC slot `0x02` to Heavy Armor (`Armor_Class_9`, `base_item == 43`) -> exact bit `0x20`!
        if let Some(Thing::Creature(c)) = server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(pc_id)))
        {
            c.data.equipment.clear();
            let mut heavy = Item::new(ObjectId(501));
            heavy.base_item = 43;
            c.data.equipment.push((0x02, heavy));
        }
        let snap2 = SimPartySnapshot::from_server(&server, &scene, None).expect("snapshot 2");
        assert_eq!(
            snap2.pc_armor_item_mask, 0x20,
            "Heavy Armor (base_item 43) in slot 0x02 must report exact mask 0x20!"
        );
    }
}
