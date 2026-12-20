//! CSWMiniGame::Load: the area's "MiniGame" struct read into the game, its player, its
//! enemies and its obstacles' scripts.

use tsl_world::gff::{Reader, Reads};

use crate::object::read_resref;
use crate::objects::{ResRef, resref_valid};
use crate::world::World;
use crate::Host;

/// Why Load stopped early.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// CRes::Demand failed (no top-level struct here).
    NoResource,
    NoPlayer,
    NoPlayerModels,
    /// No model in "Models" had a name.
    NoModel,
    NoTrack,
    /// A turret's player without a "Camera".
    NoCamera,
    /// SetPlayer gave no player.
    PlayerNotMade,
}

/// A "Models" list: each element's "Model" name when it has one, with its "RotatingModel" byte
/// (default 1).
fn read_models<R: Reader + ?Sized>(gff: &R, s: u32) -> Option<(Vec<ResRef>, Vec<bool>)> {
    let list = gff.list(s, b"Models")?;
    let mut models = Vec::new();
    let mut rotating = Vec::new();
    for i in 0..gff.list_count(&list) {
        let e = gff.list_element(&list, i).unwrap_or(u32::MAX);
        let model = read_resref(gff, e, "Model");
        if resref_valid(&model) {
            models.push(model);
            rotating.push(gff.byte(e, "RotatingModel", 1).1 != 0);
        }
    }
    Some((models, rotating))
}

impl World {
    /// CSWMiniGame::Load: from the "MiniGame" struct, Type, MovementPerSec (6 for a
    /// swoop race, 90 for a turret, else 0), LateralAccel (60), Bump_Plane, DoBumping, UseInertia
    /// DOF, Music, Far_Clip (100) and Near_Clip (0.1), CameraViewAngle (65); the "Player" (its
    /// models, track and, for a turret, camera and CameraRotate) through SetPlayer and its Load
    /// the "Mouse" axes (AxisX, AxisY, flipped by FlipAxisX/Y); each of "Enemies" with models and a
    /// track through AddEnemy and its Load; each of "Obstacles" named after an object already in the
    /// array through the obstacle's Load.
    pub fn load<R: Reader + ?Sized, H: Host + ?Sized>(&mut self, gff: &R, host: &mut H) -> Result<(), LoadError> {
        let top = gff.top_level().ok_or(LoadError::NoResource)?;
        let mg = gff.struct_from_struct(top, b"MiniGame").unwrap_or(u32::MAX);
        let kind = gff.dword(mg, "Type", 0).1 as i32;
        self.game.set_kind(kind);
        let movement_default: f32 = match self.game.kind {
            1 => 6.0,
            2 => 90.0,
            _ => 0.0,
        };
        let movement = f32::from_bits(gff.float(mg, "MovementPerSec", movement_default.to_bits()).1);
        self.game.set_movement(movement);
        self.game.lateral = f32::from_bits(gff.float(mg, "LateralAccel", 60.0f32.to_bits()).1);
        let plane = gff.dword(mg, "Bump_Plane", 0).1 as i32;
        self.game.set_bump_plane(plane);
        self.game.do_bumping = gff.byte(mg, "DoBumping", 0).1;
        self.game.use_inertia = gff.byte(mg, "UseInertia", 0).1;
        let dof = gff.dword(mg, "DOF", 0).1;
        self.game.set_dof(dof);
        self.game.music_name = read_resref(gff, mg, "Music");
        let far = f32::from_bits(gff.float(mg, "Far_Clip", 100.0f32.to_bits()).1);
        let near = f32::from_bits(gff.float(mg, "Near_Clip", 0.1f32.to_bits()).1);
        if let Some((n, f)) = self.game.set_clip_dist(near, far) {
            host.camera_clip(self.game.camera, n, f);
        }
        let angle = f32::from_bits(gff.float(mg, "CameraViewAngle", 65.0f32.to_bits()).1);
        if let Some(a) = self.game.set_view_angle(angle) {
            host.camera_view_angle(self.game.camera, a);
        }
        let player = gff.struct_from_struct(mg, b"Player").ok_or(LoadError::NoPlayer)?;
        let (models, rotating) = read_models(gff, player).ok_or(LoadError::NoPlayerModels)?;
        if models.is_empty() {
            return Err(LoadError::NoModel);
        }
        let track = read_resref(gff, player, "Track");
        if !resref_valid(&track) {
            return Err(LoadError::NoTrack);
        }
        let id = if self.game.kind == 2 {
            let camera = read_resref(gff, player, "Camera");
            if !resref_valid(&camera) {
                return Err(LoadError::NoCamera);
            }
            let rotate = gff.byte(player, "CameraRotate", 0).1 != 0;
            self.set_player(host, &models, &rotating, &track, Some((&camera, rotate)))
        } else {
            self.set_player(host, &models, &rotating, &track, None)
        };
        let id = id.ok_or(LoadError::PlayerNotMade)?;
        self.load_player(gff, host, player, id);
        if let Some(mouse) = gff.struct_from_struct(mg, b"Mouse") {
            let x = gff.dword(mouse, "AxisX", 0).1 as i32;
            self.game.set_axis_x(x);
            let y = gff.dword(mouse, "AxisY", 0).1 as i32;
            self.game.set_axis_y(y);
            if gff.byte(mouse, "FlipAxisX", 0).1 != 0 {
                self.game.axis_x = self.game.axis_x.wrapping_neg();
            }
            if gff.byte(mouse, "FlipAxisY", 0).1 != 0 {
                self.game.axis_y = self.game.axis_y.wrapping_neg();
            }
        }
        if let Some(list) = gff.list(mg, b"Enemies") {
            for i in 0..gff.list_count(&list) {
                let Some(e) = gff.list_element(&list, i) else { continue };
                let Some((models, rotating)) = read_models(gff, e) else { continue };
                if models.is_empty() {
                    continue;
                }
                let track = read_resref(gff, e, "Track");
                if !resref_valid(&track) {
                    continue;
                }
                let enemy = self.add_enemy(host, &models, &rotating, &track);
                self.load_enemy(gff, host, e, enemy);
            }
        }
        if let Some(list) = gff.list(mg, b"Obstacles") {
            for i in 0..gff.list_count(&list) {
                let Some(e) = gff.list_element(&list, i) else { continue };
                let name = read_resref(gff, e, "Name");
                if !resref_valid(&name) {
                    continue;
                }
                let text = crate::objects::resref_text(&name);
                if let Some(o) = self.objects.by_name(host, &text) {
                    self.load_obstacle(gff, host, e, o);
                }
            }
        }
        Ok(())
    }
}
