//! Creature shadows as Scene::virtual method draws them:
//! stencil volumes of the shadow-casting meshes of the characters and placeables near the
//! camera, from one light, then a dark disc under that light where the stencil says shadow.

use glam::{Mat4, Vec3};

use crate::area::ObjectKind;
use crate::particles::ParticleVertex;
use crate::scene::{Light, Scene};

/// Gobs whose squared distance from the focus Gob (the scene's point) is over this cast no
/// shadow.
pub const CAST_DISTANCE2: f32 = 1100.0;
pub const FOCUS_GOB_RADIUS: f32 = 1.0;
/// The light must be this far above the ground point.
pub const LIGHT_ABOVE_GROUND: f32 = 1.75;
/// Gobs farther than this from the scene's point cast no shadow (virtual method:
/// gated by, statically 1 and never written).
pub const CAST_FROM_FOCUS: f32 = 35.0;
/// The stencil value the frame starts at ((1 << (bits - 1)) - 1).
pub const STENCIL_CLEAR: u32 = crate::fb_effects::stencil_clear(8);

/// The disc draws where the stencil is at least this (GL_LEQUAL against 1 << (bits - 1)).
pub const STENCIL_SHADOWED: u32 = 128;

/// A mesh flagged to cast shadows (its "shadow" byte; rendered or not: the characters'
/// unrendered bone meshes cast too). The volume is built from the model's own faces and their
/// neighbours, so
/// only where the node is is kept.
pub struct ShadowCaster {
    pub instance: usize,
    pub node: usize,
    /// Always None: `casts_volume` leaves the skins out (PartSkin::Project builds nothing).
    pub skin: Option<std::rc::Rc<crate::scene::SkinBinding>>,
}

impl ShadowCaster {
    /// `positions` and `indices` are the render geometry the scene builder has at hand; the
    /// volume uses the model's own vertices and face table instead.
    pub fn new(
        instance: usize,
        node: usize,
        _positions: Vec<Vec3>,
        _indices: Vec<u32>,
        skin: Option<std::rc::Rc<crate::scene::SkinBinding>>,
    ) -> ShadowCaster {
        ShadowCaster { instance, node, skin }
    }
}

/// Whether a mesh part builds a shadow volume (the part's dispatch table, which calls
/// on every part of a casting Gob's tree):
/// - PartTriMesh::Project casts when the
/// node's shadow byte or beaming byte is set, drawn or not (the characters'
/// unrendered bone meshes), except a lightsaber (its first test, AsMdlNodeLightsaber)
/// - PartSkin::Project does nothing unless is set (and its vertex-program
/// path ), and nothing writes either (src/projections.rs `SKIN_PROJECT_ENABLED`; they
/// lie in the zeroed data past the file's image): **skin meshes never cast**. So a robed body's
/// shadow is its legs' bone meshes only, as 301NAR's live frame shows (two leg shadows, no robe).
///
/// A non-beaming mesh is also dropped when `ClipProjectionCaps` says its far cap is past
/// the camera's far plane: `projections::clip_projection_caps`, applied in `project_trimesh`.
pub fn casts_volume(mesh: &tsl_formats::mdl::Mesh) -> bool {
    use tsl_formats::mdl::MeshKind;
    let skin = matches!(mesh.kind, MeshKind::Skin(_)) && !crate::projections::SKIN_PROJECT_ENABLED;
    (mesh.shadow || mesh.beaming) && !skin && !matches!(mesh.kind, MeshKind::Lightsaber(_))
}

/// What a frame's shadows draw: the volumes' triangles in world space and the disc.
pub struct Shadow {
    pub light: Vec3,
    pub volume: Vec<[f32; 3]>,
    pub disc: Vec<ParticleVertex>,
}

/// Whether virtual method builds a Gob's volume, its tests in its order: the shadow
/// switch and the mesh byte, the model classification (4 or 0x20, read
/// by the caller into `kind`), the squared distance (dotProd, rounded to a float) from the focus
/// Gob at most 1100, the distance from the scene's point at most 35 (the same point: never the
/// deciding test), and the distance from the light below its reach.
pub fn casts(origin: Vec3, focus: Vec3, light: Vec3, reach: f32, shadow_on: bool, kind: bool) -> bool {
    if !shadow_on || !kind {
        return false;
    }
    let d = origin - focus;
    let d2 = ((d.x as f64) * (d.x as f64) + (d.y as f64) * (d.y as f64) + (d.z as f64) * (d.z as f64)) as f32;
    d2 <= CAST_DISTANCE2
        && crate::gob_lights::magnitude(focus - origin) <= CAST_FROM_FOCUS
        && crate::gob_lights::magnitude(light - origin) < reach
}

/// The player's shadow switch (internal field) in a capture sidecar's `"lights"` key (the runtime
/// clientlog/lights.rs), when it has one.
pub fn sidecar_player_shadow_on(text: &str) -> Option<bool> {
    let j = crate::diff::Json::parse(text).ok()?;
    let gobs = match j.get("lights")?.get("gobs")? {
        crate::diff::Json::Arr(v) => v,
        _ => return None,
    };
    let player = gobs.iter().find(|g| g.get("player") == Some(&crate::diff::Json::Bool(true)))?;
    Some(player.get("shadow_on")?.f64()? != 0.0)
}

pub fn sidecar_shadow_strength(text: &str) -> Option<f32> {
    let j = crate::diff::Json::parse(text).ok()?;
    let lights = j.get("lights")?;
    let record = |g: &crate::diff::Json| -> Option<f32> {
        match g.get("shadow") {
            None | Some(crate::diff::Json::Null) => Some(0.0),
            Some(_) => Some(g.get("strength")?.f64()? as f32),
        }
    };
    if let Some(focus) = lights.get("focus").filter(|f| !matches!(f, crate::diff::Json::Null)) {
        return record(focus);
    }
    let gobs = match lights.get("gobs")? {
        crate::diff::Json::Arr(v) => v,
        _ => return None,
    };
    record(gobs.iter().find(|g| g.get("player") == Some(&crate::diff::Json::Bool(true)))?)
}

impl Scene {
    /// The body instance (not an attachment) of an area object: by its tsl-world id when it has
    /// one (`--state` moves and turns instances, so their `placed` no longer equals the area's),
    /// else by the whole record.
    pub fn instance_of(&self, placed: &crate::area::Placed) -> Option<usize> {
        self.instances.iter().position(|i| {
            i.attach.is_none()
                && i.chunk_of.is_none()
                && match placed.object {
                    Some(id) => i.placed.kind == placed.kind && i.placed.object == Some(id),
                    None => i.placed == *placed,
                }
        })
    }

    /// The focus Gob's position: the scene's point, the leader's feet.
    pub fn focus_point(&self) -> Option<Vec3> {
        Some(self.instances[self.shadow_focus?].base.w_axis.truncate())
    }

    /// The shadow-casting light: the first light of the focus Gob's illumination list with the
    /// shadow word set (EnableHighestPriorityLightsFade on the scene's own record).
    pub fn shadow_light(&self) -> Option<&Light> {
        let at = self.focus_point()?;
        self.gob_lights(at, FOCUS_GOB_RADIUS).into_iter().map(|(l, _)| l).find(|l| l.shadow)
    }

    pub fn shadow_on(&self, instance: usize) -> bool {
        let mut owner = instance;
        while let Some((parent, _)) = self.instances[owner].attach {
            owner = parent;
        }
        self.player_shadow_on || Some(owner) != self.shadow_focus
    }

    /// This frame's shadow volumes and disc, if the focus Gob has a shadow light high enough
    /// above it, with no far plane to clip the volumes to (see `shadow_for`).
    pub fn shadow(&self) -> Option<Shadow> {
        self.shadow_for(None)
    }

    /// This frame's shadow volumes and disc. `camera` is the camera's position, its forward
    /// direction and its far distance: the plane hands the parts is the camera's
    /// plane at ` + 0x10` (Camera::virtual method builds six planes; the second is the far
    /// plane, normal (0, 0, -1) and w = -far in view space), moved 0.05 nearer; a light with a
    /// radius over 1000 gets the plane (0, 0, -1, -0.1) instead.
    pub fn shadow_for(&self, camera: Option<(Vec3, Vec3, f32)>) -> Option<Shadow> {
        self.shadow_for_with_opacity(camera, 0.5)
    }

    /// Like [`Scene::shadow_for`], scaling the shadow disc opacity by `shadow_alpha`
    /// (`.are` `ShadowOpacity / 100.0`, optionally dimmed by `weather.shadow_alpha`; vanilla
    /// default is `0.5`).
    pub fn shadow_for_with_opacity(&self, camera: Option<(Vec3, Vec3, f32)>, shadow_alpha: f32) -> Option<Shadow> {
        if !self.shadows_enabled {
            return None;
        }
        let light = self.shadow_light()?;
        if self.lighting.sun_map_enabled && light.owner == usize::MAX {
            return None;
        }
        let ground = self.focus_point()?;
        if light.position.z <= ground.z + LIGHT_ABOVE_GROUND {
            return None;
        }
        let reach = if light.shadow_radius > 0.0 { light.shadow_radius } else { light.radius };
        // lifts the light by its vertical displacement for the volumes.
        let source = light.position + Vec3::new(0.0, 0.0, light.vertical);
        // At strength 0 (the light just changed, or the record has none) the fan's alpha is 0
        // and the volumes write only the stencil: nothing shows.
        if disc_alpha_with_opacity(self.shadow_strength, shadow_alpha) == 0 {
            return None;
        }
        let disc = disc_with_opacity(light, reach, ground, self.shadow_strength, shadow_alpha);
        let plane: [f32; 4] = if light.radius > 1000.0 {
            [0.0, 0.0, -1.0, -0.1]
        } else {
            match camera {
                // The far plane in world space: n . (p - position) - far, 0.05 nearer.
                Some((position, forward, far)) => [forward.x, forward.y, forward.z, -far - forward.dot(position) + 0.05],
                // No camera: a plane no volume can be past.
                None => [0.0, 0.0, -1.0, -1.0e30],
            }
        };
        let mut volume = Vec::new();
        for caster in &self.shadow_casters {
            let inst = &self.instances[caster.instance];
            // A Gob out of the scene (a creature's instance that left it, src/control_follow.rs; a
            // detached effect's model) is not drawn and casts nothing.
            if inst.hidden {
                continue;
            }
            let classification = inst.model.classification;
            let kind = matches!(inst.placed.kind, ObjectKind::Creature | ObjectKind::Placeable) && classification & (0x4 | 0x20) != 0;
            let origin = inst.world[0].w_axis.truncate();
            if !casts(origin, ground, light.position, reach, self.shadow_on(caster.instance), kind) {
                continue;
            }
            let Some(tsl_formats::mdl::Part::Mesh(mesh)) = inst.model.nodes.get(caster.node).map(|n| &n.part) else { continue };
            // A beaming part is drawn in colour with the stencil mask off (
            // projections::BEAM_COLOUR), not counted into the stencil; no mesh of the install beams.
            if mesh.beaming {
                continue;
            }
            let (_, rotation, translation) = inst.world[caster.node].to_scale_rotation_translation();
            if let Some(triangles) = part_volume(mesh, inst.world[caster.node], rotation, translation, source, reach, plane) {
                volume.extend(triangles);
            }
        }
        if volume.is_empty() {
            return None;
        }
        Some(Shadow { light: light.position, volume, disc })
    }
}

/// One part's volume ( moving the light and the plane into the part's space, then
/// `PartTriMesh::Project`), as world-space triangles. The part's space is its position and
/// orientation without the scale ( rotates and moves; `glScalef` follows it for the
/// part's own vertices only), `world` is the whole node-to-world transform.
pub fn part_volume(
    mesh: &tsl_formats::mdl::Mesh,
    world: Mat4,
    rotation: glam::Quat,
    translation: Vec3,
    light: Vec3,
    reach: f32,
    plane: [f32; 4],
) -> Option<Vec<[f32; 3]>> {
    let inverse = rotation.inverse();
    let local_light = (inverse * (light - translation)).to_array();
    // The plane's normal turns with the part, its w gains the normal . the part's position.
    let normal = Vec3::new(plane[0], plane[1], plane[2]);
    let local_plane = {
        let n = inverse * normal;
        [n.x, n.y, n.z, plane[3] + normal.dot(translation)]
    };
    let projection = crate::projections::project_trimesh(&mesh.vertices, &mesh.faces, mesh.shadow, mesh.beaming, local_light, reach, local_plane)?;
    Some(projection.triangles().into_iter().flatten().map(|v| world.transform_point3(Vec3::from(v)).to_array()).collect())
}

/// The disc's centre alpha: `strength * 0.5 * 255.0` stored by
/// fistp with the rounding control set to truncate, so full strength
/// gives 127, not 128.
pub fn disc_alpha(strength: f32) -> u8 {
    disc_alpha_with_opacity(strength, 0.5)
}

/// The disc's centre alpha scaled by an explicit `shadow_alpha` (`ShadowOpacity / 100.0`,
/// clamped to `0.0..=1.0`, matching `weather.shadow_alpha` including lightning dim).
pub fn disc_alpha_with_opacity(strength: f32, shadow_alpha: f32) -> u8 {
    let opacity = shadow_alpha.clamp(0.0, 1.0);
    ((strength as f64) * (opacity as f64) * 255.0).trunc().clamp(0.0, 255.0) as u8
}

pub fn disc(light: &Light, reach: f32, ground: Vec3, strength: f32) -> Vec<ParticleVertex> {
    disc_with_opacity(light, reach, ground, strength, 0.5)
}

pub fn disc_with_opacity(light: &Light, reach: f32, ground: Vec3, strength: f32, shadow_alpha: f32) -> Vec<ParticleVertex> {
    if reach == 0.0 {
        return Vec::new();
    }
    let (centre, radius) = if reach <= 50.0 {
        let dz = (light.position.z - ground.z).abs();
        let r2 = (reach * reach - dz * dz).max(0.0);
        (Vec3::new(light.position.x, light.position.y, ground.z), r2.sqrt())
    } else {
        (ground, 50.0)
    };
    let alpha = disc_alpha_with_opacity(strength, shadow_alpha);
    let vertex = |p: Vec3, a: u8| ParticleVertex { position: p.to_array(), colour: [0, 0, 0, a], uv: [0.0, 0.0] };
    let ring: Vec<Vec3> = (0..10)
        .map(|k| {
            let angle = k as f32 * 0.698_131_74;
            centre + Vec3::new(radius * angle.cos(), radius * angle.sin(), 0.0)
        })
        .collect();
    let mut out = Vec::with_capacity(9 * 3);
    for k in 0..9 {
        out.extend([vertex(centre, alpha), vertex(ring[k], 0), vertex(ring[k + 1], 0)]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disc_under_the_light() {
        let light = Light {
            position: Vec3::new(1.0, 2.0, 5.0),
            colour: Vec3::ONE,
            plain: Vec3::ONE,
            radius: 5.0,
            ambient_only: false,
            lights_objects: true,
            affect_dynamic: false,
            dynamic_type: true,
            shadow: true,
            shadow_radius: 0.0,
            vertical: 0.0,
            owner: 0,
            node: None,
            base: (Vec3::ONE, 5.0, 1.0),
            ..Default::default()
        };
        let d = disc(&light, 5.0, Vec3::new(0.0, 0.0, 2.0), 1.0);
        assert_eq!(d.len(), 27);
        // √(25 − 9) = 4 about (1, 2, 2); the centre at trunc(127.5) = 127, the rim at 0.
        let r = (Vec3::from(d[1].position) - Vec3::new(1.0, 2.0, 2.0)).length();
        assert!((r - 4.0).abs() < 1e-4);
        for tri in d.as_chunks::<3>().0 {
            assert_eq!(tri[0].colour, [0, 0, 0, 127]);
            assert_eq!((tri[1].colour, tri[2].colour), ([0; 4], [0; 4]));
        }
        // fistp truncates: 0.5 strength is 63.75 -> 63, 0.99 is 126.2 -> 126.
        assert_eq!((disc_alpha(1.0), disc_alpha(0.5), disc_alpha(0.99), disc_alpha(0.0)), (127, 63, 126, 0));
        // Explicit shadow_alpha scaling (ShadowOpacity / 100 & lightning dim).
        assert_eq!(disc_alpha_with_opacity(1.0, 0.8), 204);
        assert_eq!(disc_alpha_with_opacity(1.0, 0.5 * 0.4), 51);
        assert_eq!(disc_alpha_with_opacity(1.0, 0.0), 0);
        let d_dim = disc_with_opacity(&light, 5.0, Vec3::new(0.0, 0.0, 2.0), 1.0, 0.2);
        assert_eq!(d_dim[0].colour, [0, 0, 0, 51]);
    }

    #[test]
    fn volumes_are_gated_at_the_focus_gob_not_the_camera() {
        // 301NAR's player and AuroraLight06 (radius 6.5, 5.64 away): a volume. The camera plays
        // no part: virtual method measures from the focus Gob.
        let player = Vec3::new(-109.75, 29.86, 9.665);
        let light = Vec3::new(-105.43, 31.08, 13.08);
        assert!(casts(player, player, light, 6.5, true, true));
        // 1100 is inclusive (dotProd <= 1100 casts): (33.166..., 0, 0) has d² = 1100 as a float.
        let edge = Vec3::new(1100f32.sqrt(), 0.0, 0.0);
        assert_eq!(((edge.x as f64) * (edge.x as f64)) as f32, 1100.0);
        assert!(casts(edge, Vec3::ZERO, edge + Vec3::new(0.0, 0.0, 1.0), 6.5, true, true));
        let past = Vec3::new(33.2, 0.0, 0.0);
        assert!(!casts(past, Vec3::ZERO, past + Vec3::new(0.0, 0.0, 1.0), 6.5, true, true));
        // The old camera gate dropped a player 40 from the camera; the focus gate keeps it.
        let camera = player + Vec3::new(40.0, 0.0, 0.0);
        assert!((player - camera).length_squared() > CAST_DISTANCE2);
        assert!(casts(player, player, light, 6.5, true, true));
        // The reach is strict: a light exactly 6.5 away doesn't reach.
        assert!(!casts(player, player, player + Vec3::new(0.0, 0.0, 6.5), 6.5, true, true));
        // The shadow switch and the classification gate first.
        assert!(!casts(player, player, light, 6.5, false, true));
        assert!(!casts(player, player, light, 6.5, true, false));
    }

    #[test]
    fn the_sidecar_gives_the_players_shadow_switch() {
        let with = r#"{"module": "301nar", "lights": {"gobs": [
            {"id": "0x80000001", "player": false, "shadow_on": 1},
            {"id": "0xffffffff", "player": true, "shadow_on": 0}]}}"#;
        assert_eq!(sidecar_player_shadow_on(with), Some(false));
        assert_eq!(sidecar_player_shadow_on(&with.replace("\"shadow_on\": 0", "\"shadow_on\": 1")), Some(true));
        // A sidecar from before the lights key: the game's switch is unknown.
        assert_eq!(sidecar_player_shadow_on(r#"{"module": "301nar"}"#), None);
    }

    #[test]
    fn the_sidecar_gives_the_shadows_strength() {
        let har3 = r#"{"lights": {"vp_count_global": 0, "gobs": [
            {"id": "0xffffffff", "player": true, "hidden": 1, "shadow_on": 1, "has_mesh": 1,
             "scene_shadow": false, "strength": 0, "lights": [], "shadow": null}],
            "focus": null, "skipped": ["no readable scene"]}}"#;
        assert_eq!(sidecar_shadow_strength(har3), Some(0.0));
        assert_eq!(disc_alpha(sidecar_shadow_strength(har3).unwrap()), 0);
        // 301NAR_8000: AuroraLight06 at strength 1, the leg shadows the game draws.
        let nar8 = r#"{"lights": {"gobs": [
            {"id": "0x80000002", "player": false, "strength": 0, "shadow": null},
            {"id": "0xfffffff3", "player": true, "shadow_on": 1, "strength": 1,
             "shadow": {"position": [-105.43111, 31.08457, 13.0836], "radius": 6.5, "shadow": 1}}],
            "focus": null}}"#;
        assert_eq!(sidecar_shadow_strength(nar8), Some(1.0));
        // A light with the record's strength still fading in, and the shadow light gone with a
        // stale strength left behind.
        assert_eq!(sidecar_shadow_strength(&nar8.replace("\"strength\": 1", "\"strength\": 0.5")), Some(0.5));
        let stale = r#"{"lights": {"gobs": [{"player": true, "strength": 1, "shadow": null}], "focus": null}}"#;
        assert_eq!(sidecar_shadow_strength(stale), Some(0.0));
        // The focus Gob's record, when the runtime read it, is the one the pass uses.
        let focus = r#"{"lights": {"gobs": [{"player": true, "strength": 0, "shadow": null}],
            "focus": {"id": "0x0", "player": false, "scene_shadow": true, "strength": 0.75, "shadow": {"position": [1, 2, 20]}}}}"#;
        assert_eq!(sidecar_shadow_strength(focus), Some(0.75));
        // A sidecar from before the lights key: unknown.
        assert_eq!(sidecar_shadow_strength(r#"{"module": "151har"}"#), None);
    }
}
