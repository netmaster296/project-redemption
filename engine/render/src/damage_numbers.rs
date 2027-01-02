//! Universal floating damage numbers and locked door/container bash hit feedback.
//!
//! Architecture follows the Tier-2 / Tier-3 split:
//! - [`core`]: Game-agnostic floating combat-number pool, animation curves (ease-out upward rise,
//!   impact pop scale, final-35% alpha fade), deterministic radial/horizontal anti-stacking jitter,
//!   3D world-to-2D viewport projection with behind-camera and frustum culling, and 2D quad vertex
//!   emission matching `redeemed_hud::UiVertex` (`pos`, `uv`, `color`).
//! - [`kotor_adapter`]: KOTOR II bridge ingesting both Classic `tsl-sim` / `tsl-net` attacks and
//!   Redeemed Action Combat hits, plus the locked door/container bash feedback solver
//!   ([`kotor_adapter::BashFeedbackPlan`]) using verified retail `chitin.key` SFX ResRefs.

pub use core::{
    CLIP_W_MIN, CombatCallout, DamageFontRef, DamageNumberKind, DamageNumberPool,
    DamageNumberVertex, DamageQuadBuffers, FADE_START_FRAC, FloatingNumberEntry,
    LIFETIME_CALLOUT_S, LIFETIME_CRIT_S, LIFETIME_FORCE_S, LIFETIME_HEAL_S, LIFETIME_NORMAL_S,
    LIFETIME_TAKEN_S, MAX_FLOATING_NUMBERS, ProjectedDamageNumber, SCREEN_EDGE_MARGIN_PX,
    build_damage_number_quads, project_world_to_screen,
};

// ============================================================================
// Tier-2 Engine Core (Game-Agnostic Floating Number Pool, Projection & Quads)
// ============================================================================

pub mod core {
    use bytemuck::{Pod, Zeroable};

    /// Bounded pool capacity so large multi-enemy battles never allocate unboundedly.
    pub const MAX_FLOATING_NUMBERS: usize = 96;
    /// Default lifetimes in seconds per combat readout kind.
    pub const LIFETIME_NORMAL_S: f32 = 0.95;
    pub const LIFETIME_CRIT_S: f32 = 1.25;
    pub const LIFETIME_FORCE_S: f32 = 1.05;
    pub const LIFETIME_HEAL_S: f32 = 1.00;
    pub const LIFETIME_TAKEN_S: f32 = 1.00;
    pub const LIFETIME_CALLOUT_S: f32 = 0.85;
    /// Normalized lifetime fraction where alpha fade-out begins (fades over final 35%).
    pub const FADE_START_FRAC: f32 = 0.65;
    /// Minimum homogeneous clip `w` required to consider a 3D anchor in front of the camera.
    pub const CLIP_W_MIN: f32 = 1e-4;
    /// Safe viewport inset (pixels) keeping projected labels readable near screen edges.
    pub const SCREEN_EDGE_MARGIN_PX: f32 = 24.0;
    /// Minimum screen-space separation (pixels) enforced between simultaneous cluster hits.
    const CLUSTER_MIN_SEP_PX: f32 = 26.0;
    /// World-space radius squared (meters^2) for grouping nearby simultaneous hits.
    const CLUSTER_WORLD_RADIUS_SQ: f32 = 1.5 * 1.5;
    /// Age window (seconds) during which existing entries participate in anti-stacking separation.
    const CLUSTER_ACTIVE_AGE_S: f32 = 0.65;

    /// Deterministic radial/horizontal fan lanes (px) for rapid multi-hit bursts
    /// (Flurry, Rapid Shot, Dual-Wield, Force Storm, door bashing).
    const ANTI_STACK_LANES: [[f32; 2]; 8] = [
        [0.0, 0.0],
        [34.0, -14.0],
        [-34.0, -14.0],
        [64.0, -28.0],
        [-64.0, -28.0],
        [24.0, -44.0],
        [-24.0, -44.0],
        [0.0, -58.0],
    ];

    /// Compact ASCII combat callout tag shown when an attack misses, is parried/deflected,
    /// saved, resisted, triggers stagger, or bashes an object.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum CombatCallout {
        Miss,
        Parry,
        Deflect,
        Saved,
        Resist,
        Stagger,
        BashHit,
    }

    impl CombatCallout {
        /// Pure 7-bit ASCII display string for this callout.
        pub const fn label(self) -> &'static str {
            match self {
                Self::Miss => "MISS",
                Self::Parry => "PARRY",
                Self::Deflect => "DEFLECT",
                Self::Saved => "SAVED",
                Self::Resist => "RESIST",
                Self::Stagger => "STAGGER",
                Self::BashHit => "BASH",
            }
        }
    }

    /// Semantic category driving text formatting, KOTOR-readable palette, pop scale, and rise rate.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum DamageNumberKind {
        NormalDamage,
        CriticalHit,
        ForceDamage,
        Heal,
        PlayerDamageTaken,
        Callout(CombatCallout),
    }

    impl DamageNumberKind {
        /// Formats the pure 7-bit ASCII text displayed for this kind and integer magnitude.
        pub fn format_text(self, amount: i32) -> String {
            match self {
                Self::NormalDamage => format!("{}", amount.max(0)),
                Self::CriticalHit => format!("{}!", amount.max(0)),
                Self::ForceDamage => format!("{}", amount.max(0)),
                Self::Heal => format!("+{}", amount.max(0)),
                Self::PlayerDamageTaken => format!("-{}", amount.saturating_abs()),
                Self::Callout(callout) => callout.label().to_string(),
            }
        }

        /// High-contrast RGBA color palette tailored for readability over dark & bright scenes.
        pub const fn color_rgba(self) -> [f32; 4] {
            match self {
                // Crisp warm white / bright amber
                Self::NormalDamage => [1.00, 0.94, 0.80, 1.0],
                // Bold gleaming gold
                Self::CriticalHit => [1.00, 0.82, 0.18, 1.0],
                // Electric violet-cyan
                Self::ForceDamage => [0.56, 0.78, 1.00, 1.0],
                // Soft emerald
                Self::Heal => [0.32, 0.95, 0.48, 1.0],
                // Crimson
                Self::PlayerDamageTaken => [0.96, 0.24, 0.22, 1.0],
                // Compact gold for active combat deflections/parries/stagger; crisp silver for misses/resists
                Self::Callout(
                    CombatCallout::Parry | CombatCallout::Deflect | CombatCallout::Stagger,
                ) => [0.96, 0.84, 0.44, 1.0],
                Self::Callout(
                    CombatCallout::Miss
                    | CombatCallout::Saved
                    | CombatCallout::Resist
                    | CombatCallout::BashHit,
                ) => [0.82, 0.86, 0.92, 1.0],
            }
        }

        /// Default lifetime in seconds.
        pub const fn lifetime_s(self) -> f32 {
            match self {
                Self::NormalDamage => LIFETIME_NORMAL_S,
                Self::CriticalHit => LIFETIME_CRIT_S,
                Self::ForceDamage => LIFETIME_FORCE_S,
                Self::Heal => LIFETIME_HEAL_S,
                Self::PlayerDamageTaken => LIFETIME_TAKEN_S,
                Self::Callout(_) => LIFETIME_CALLOUT_S,
            }
        }

        /// Base unscaled glyph height in virtual viewport pixels.
        pub const fn base_font_height_px(self) -> f32 {
            match self {
                Self::NormalDamage => 20.0,
                Self::CriticalHit => 26.0,
                Self::ForceDamage => 22.0,
                Self::Heal => 20.0,
                Self::PlayerDamageTaken => 21.0,
                Self::Callout(_) => 17.0,
            }
        }

        /// Nominal upward rise rate (pixels/sec) before ease-out deceleration.
        pub const fn rise_px_s(self) -> f32 {
            match self {
                Self::NormalDamage => 54.0,
                Self::CriticalHit => 66.0,
                Self::ForceDamage => 58.0,
                Self::Heal => 48.0,
                Self::PlayerDamageTaken => 52.0,
                Self::Callout(_) => 44.0,
            }
        }

        /// Fast overshoot pop-scale curve (`1.35x -> 1.0x` normal, `1.65x -> 1.25x` crit).
        pub fn pop_scale_at(self, age_s: f32) -> f32 {
            let age = if age_s.is_finite() { age_s.max(0.0) } else { 0.0 };
            let (peak, settle, duration) = match self {
                Self::CriticalHit => (1.65_f32, 1.25_f32, 0.20_f32),
                Self::Callout(_) => (1.20_f32, 0.95_f32, 0.14_f32),
                Self::NormalDamage
                | Self::ForceDamage
                | Self::Heal
                | Self::PlayerDamageTaken => (1.35_f32, 1.00_f32, 0.16_f32),
            };
            let u = (age / duration).clamp(0.0, 1.0);
            // Cubic ease-out from impact overshoot peak down to settled reading scale.
            let ease = 1.0 - (1.0 - u) * (1.0 - u) * (1.0 - u);
            peak + (settle - peak) * ease
        }

        /// Clean alpha envelope: solid `1.0` for the first 65% of lifetime, smooth fade over final 35%.
        pub fn alpha_at(self, age_s: f32, lifetime_s: f32) -> f32 {
            if !age_s.is_finite() || !lifetime_s.is_finite() || lifetime_s <= 0.0 {
                return 0.0;
            }
            let frac = (age_s / lifetime_s).clamp(0.0, 1.0);
            if frac <= FADE_START_FRAC {
                1.0
            } else {
                let tail = ((frac - FADE_START_FRAC) / (1.0 - FADE_START_FRAC)).clamp(0.0, 1.0);
                let rem = 1.0 - tail;
                (rem * rem).clamp(0.0, 1.0)
            }
        }
    }

    /// One live floating combat number or callout tracked inside [`DamageNumberPool`].
    #[derive(Clone, Debug, PartialEq)]
    pub struct FloatingNumberEntry {
        pub id: u64,
        pub target_id: Option<u32>,
        pub world_pos: [f32; 3],
        pub kind: DamageNumberKind,
        pub amount: i32,
        pub text: String,
        pub color: [f32; 4],
        pub age_s: f32,
        pub lifetime_s: f32,
        pub rise_px_s: f32,
        pub lane_offset_px: [f32; 2],
        pub world_jitter: [f32; 3],
    }

    impl FloatingNumberEntry {
        /// Normalized age in `[0.0, 1.0]`.
        pub fn progress_01(&self) -> f32 {
            if !self.age_s.is_finite() || !self.lifetime_s.is_finite() || self.lifetime_s <= 0.0 {
                return 1.0;
            }
            (self.age_s / self.lifetime_s).clamp(0.0, 1.0)
        }

        /// Current impact-pop scale multiplier.
        pub fn current_scale(&self) -> f32 {
            self.kind.pop_scale_at(self.age_s)
        }

        /// Current opacity in `[0.0, 1.0]` (full opacity until 65%, fading over final 35%).
        pub fn current_alpha(&self) -> f32 {
            self.kind.alpha_at(self.age_s, self.lifetime_s)
        }

        /// Current upward vertical travel in screen pixels with smooth ease-out deceleration.
        pub fn current_rise_px(&self) -> f32 {
            let frac = self.progress_01();
            let ease_out = 1.0 - (1.0 - frac) * (1.0 - frac);
            self.rise_px_s * self.lifetime_s * 0.65 * ease_out
        }

        /// Returns `true` once this entry has reached or exceeded its lifetime.
        pub fn is_expired(&self) -> bool {
            !self.age_s.is_finite() || !self.lifetime_s.is_finite() || self.age_s >= self.lifetime_s
        }
    }

    /// Screen-projected, animation-evaluated floating number ready for 2D HUD rendering.
    #[derive(Clone, Debug, PartialEq)]
    pub struct ProjectedDamageNumber {
        pub id: u64,
        pub screen_pos: [f32; 2],
        pub depth_ndc: f32,
        pub text: String,
        pub kind: DamageNumberKind,
        pub color: [f32; 4],
        pub scale: f32,
        pub font_height_px: f32,
        pub alpha: f32,
        pub is_crit: bool,
    }

    /// Bounded pool managing live floating combat numbers, deterministic anti-stacking,
    /// Options toggle gating, and 3D->2D frustum projection.
    #[derive(Clone, Debug)]
    pub struct DamageNumberPool {
        entries: Vec<FloatingNumberEntry>,
        capacity: usize,
        enabled: bool,
        next_id: u64,
        spawn_seq: u32,
    }

    impl Default for DamageNumberPool {
        fn default() -> Self {
            Self::new()
        }
    }

    impl DamageNumberPool {
        /// Creates an enabled pool with default bounded capacity [`MAX_FLOATING_NUMBERS`] (96).
        pub fn new() -> Self {
            Self::with_capacity(MAX_FLOATING_NUMBERS)
        }

        /// Creates an enabled pool with explicit bounded capacity (minimum 1).
        pub fn with_capacity(capacity: usize) -> Self {
            let cap = capacity.max(1);
            Self {
                entries: Vec::with_capacity(cap),
                capacity: cap,
                enabled: true,
                next_id: 1,
                spawn_seq: 0,
            }
        }

        /// Enables or disables floating number emission and projection (Options -> HUD toggle).
        /// Disabling immediately clears any stale active entries.
        pub fn set_enabled(&mut self, enabled: bool) {
            self.enabled = enabled;
            if !enabled {
                self.entries.clear();
            }
        }

        /// Returns whether floating damage numbers are currently enabled.
        pub fn is_enabled(&self) -> bool {
            self.enabled
        }

        /// Clears all active floating numbers without freeing pool storage.
        pub fn clear(&mut self) {
            self.entries.clear();
        }

        pub fn len(&self) -> usize {
            self.entries.len()
        }

        pub fn is_empty(&self) -> bool {
            self.entries.is_empty()
        }

        pub fn capacity(&self) -> usize {
            self.capacity
        }

        pub fn entries(&self) -> &[FloatingNumberEntry] {
            &self.entries
        }

        /// Spawns a floating combat number or callout at `world_pos`.
        ///
        /// Returns `None` when disabled or when `world_pos` contains `NaN`/`Inf`.
        /// When the pool is full, the oldest entry is evicted so memory stays strictly bounded.
        pub fn spawn(
            &mut self,
            world_pos: [f32; 3],
            kind: DamageNumberKind,
            amount: i32,
            target_id: Option<u32>,
        ) -> Option<u64> {
            if !self.enabled || !is_finite_vec3(world_pos) {
                return None;
            }
            let (lane_offset_px, world_jitter) = self.pick_anti_stack_offset(world_pos, target_id);
            if self.entries.len() >= self.capacity {
                // Evict oldest entry (highest normalized progress, tie-broken by lowest id).
                let evict_idx = self
                    .entries
                    .iter()
                    .enumerate()
                    .max_by(|(_, a), (_, b)| {
                        a.progress_01()
                            .total_cmp(&b.progress_01())
                            .then_with(|| b.id.cmp(&a.id))
                    })
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                self.entries.remove(evict_idx);
            }
            let id = self.next_id;
            self.next_id = self.next_id.wrapping_add(1).max(1);
            self.spawn_seq = self.spawn_seq.wrapping_add(1);
            let entry = FloatingNumberEntry {
                id,
                target_id,
                world_pos,
                kind,
                amount,
                text: kind.format_text(amount),
                color: kind.color_rgba(),
                age_s: 0.0,
                lifetime_s: kind.lifetime_s(),
                rise_px_s: kind.rise_px_s(),
                lane_offset_px,
                world_jitter,
            };
            self.entries.push(entry);
            Some(id)
        }

        /// Advances all active floating numbers by `dt_s` seconds and removes expired entries.
        /// Non-finite or non-positive `dt_s` values are safely ignored.
        pub fn update(&mut self, dt_s: f32) {
            if !dt_s.is_finite() || dt_s <= 0.0 {
                return;
            }
            for e in &mut self.entries {
                e.age_s += dt_s;
            }
            self.entries.retain(|e| !e.is_expired());
        }

        /// Projects all active visible entries into 2D screen coordinates (`0..width`, `0..height`)
        /// using column-major `view_proj` (matching `glam::Mat4::to_cols_array_2d()`).
        ///
        /// Entries behind the camera (`clip_w <= CLIP_W_MIN`), outside frustum bounds, or with
        /// non-finite inputs are culled cleanly. Output is sorted back-to-front with crits on top.
        pub fn project_all(
            &self,
            view_proj: &[[f32; 4]; 4],
            viewport: (f32, f32),
        ) -> Vec<ProjectedDamageNumber> {
            if !self.enabled || !is_valid_viewport(viewport) || !is_finite_mat4(view_proj) {
                return Vec::new();
            }
            let (vw, vh) = viewport;
            let margin_x = SCREEN_EDGE_MARGIN_PX.min(vw * 0.45);
            let margin_y = SCREEN_EDGE_MARGIN_PX.min(vh * 0.45);
            let mut out = Vec::with_capacity(self.entries.len());
            for e in &self.entries {
                if e.is_expired() {
                    continue;
                }
                let anchor = [
                    e.world_pos[0] + e.world_jitter[0],
                    e.world_pos[1] + e.world_jitter[1],
                    e.world_pos[2] + e.world_jitter[2],
                ];
                let Some(([sx, sy], depth_ndc)) = project_world_to_screen(anchor, view_proj, viewport)
                else {
                    continue;
                };
                let alpha = e.current_alpha();
                if alpha <= 1e-4 {
                    continue;
                }
                let scale = e.current_scale();
                let rise_px = e.current_rise_px();
                let px = (sx + e.lane_offset_px[0]).clamp(margin_x, (vw - margin_x).max(margin_x));
                let py = (sy + e.lane_offset_px[1] - rise_px)
                    .clamp(margin_y, (vh - margin_y).max(margin_y));
                let mut color = e.color;
                color[3] = (color[3] * alpha).clamp(0.0, 1.0);
                out.push(ProjectedDamageNumber {
                    id: e.id,
                    screen_pos: [px, py],
                    depth_ndc,
                    text: e.text.clone(),
                    kind: e.kind,
                    color,
                    scale,
                    font_height_px: e.kind.base_font_height_px() * scale,
                    alpha,
                    is_crit: e.kind == DamageNumberKind::CriticalHit,
                });
            }
            // Draw farther numbers first and critical hits on top of regular hits.
            out.sort_by(|a, b| {
                a.is_crit
                    .cmp(&b.is_crit)
                    .then_with(|| b.depth_ndc.total_cmp(&a.depth_ndc))
                    .then_with(|| a.id.cmp(&b.id))
            });
            out
        }

        fn pick_anti_stack_offset(
            &self,
            world_pos: [f32; 3],
            target_id: Option<u32>,
        ) -> ([f32; 2], [f32; 3]) {
            let mut siblings: Vec<[f32; 2]> = Vec::new();
            for e in &self.entries {
                if e.age_s > CLUSTER_ACTIVE_AGE_S {
                    continue;
                }
                let same_target =
                    target_id.is_some() && e.target_id.is_some() && target_id == e.target_id;
                let dx = e.world_pos[0] - world_pos[0];
                let dy = e.world_pos[1] - world_pos[1];
                let dz = e.world_pos[2] - world_pos[2];
                let dist_sq = dx * dx + dy * dy + dz * dz;
                if same_target || dist_sq <= CLUSTER_WORLD_RADIUS_SQ {
                    // Compare against each sibling's current effective screen-offset including rise.
                    siblings.push([
                        e.lane_offset_px[0],
                        e.lane_offset_px[1] - e.current_rise_px(),
                    ]);
                }
            }
            let min_sep_sq = CLUSTER_MIN_SEP_PX * CLUSTER_MIN_SEP_PX;
            let count = siblings.len();
            let mut chosen = ANTI_STACK_LANES[count % ANTI_STACK_LANES.len()];
            let ring = (count / ANTI_STACK_LANES.len()) as f32;
            if ring > 0.0 {
                let sign = if count % 2 == 0 { 1.0 } else { -1.0 };
                chosen[0] += sign * ring * 18.0;
                chosen[1] -= ring * 24.0;
            }
            // Verify minimum separation against every active sibling; step outward if needed.
            let mut attempt = 0usize;
            while attempt < 16 {
                let overlaps = siblings.iter().any(|s| {
                    let ox = chosen[0] - s[0];
                    let oy = chosen[1] - s[1];
                    ox * ox + oy * oy < min_sep_sq
                });
                if !overlaps {
                    break;
                }
                attempt += 1;
                let lane_idx = (count + attempt) % ANTI_STACK_LANES.len();
                let extra_ring = ((count + attempt) / ANTI_STACK_LANES.len()) as f32;
                let base = ANTI_STACK_LANES[lane_idx];
                let sign = if (count + attempt) % 2 == 0 { 1.0 } else { -1.0 };
                chosen = [
                    base[0] + sign * extra_ring * 20.0,
                    base[1] - extra_ring * 26.0,
                ];
            }
            // Tiny deterministic world-space Z stagger so multi-hits stay distinct under camera turn.
            let slot = (count as u32).wrapping_add(self.spawn_seq) % 8;
            let z_stagger = (slot as f32) * 0.04;
            let world_jitter = [0.0, 0.0, z_stagger];
            (chosen, world_jitter)
        }
    }

    /// Projects a 3D world point using a column-major 4x4 `view_proj` matrix into viewport pixels
    /// `(0..width, 0..height)` plus NDC depth `z` in `[0.0, 1.0]`.
    ///
    /// Returns `None` when behind the camera (`clip_w <= CLIP_W_MIN`), outside frustum bounds,
    /// or when any input is non-finite.
    pub fn project_world_to_screen(
        world: [f32; 3],
        view_proj: &[[f32; 4]; 4],
        viewport: (f32, f32),
    ) -> Option<([f32; 2], f32)> {
        if !is_finite_vec3(world) || !is_valid_viewport(viewport) || !is_finite_mat4(view_proj) {
            return None;
        }
        let x = world[0];
        let y = world[1];
        let z = world[2];
        // Column-major matrix multiply: clip = M * [x, y, z, 1]^T.
        let clip_x =
            view_proj[0][0] * x + view_proj[1][0] * y + view_proj[2][0] * z + view_proj[3][0];
        let clip_y =
            view_proj[0][1] * x + view_proj[1][1] * y + view_proj[2][1] * z + view_proj[3][1];
        let clip_z =
            view_proj[0][2] * x + view_proj[1][2] * y + view_proj[2][2] * z + view_proj[3][2];
        let clip_w =
            view_proj[0][3] * x + view_proj[1][3] * y + view_proj[2][3] * z + view_proj[3][3];
        if !clip_w.is_finite() || clip_w <= CLIP_W_MIN {
            return None;
        }
        let inv_w = 1.0 / clip_w;
        let ndc_x = clip_x * inv_w;
        let ndc_y = clip_y * inv_w;
        let ndc_z = clip_z * inv_w;
        if !ndc_x.is_finite() || !ndc_y.is_finite() || !ndc_z.is_finite() {
            return None;
        }
        if !(0.0..=1.0).contains(&ndc_z) {
            return None;
        }
        if ndc_x.abs() > 1.15 || ndc_y.abs() > 1.15 {
            return None;
        }
        let sx = (ndc_x * 0.5 + 0.5) * viewport.0;
        let sy = (0.5 - ndc_y * 0.5) * viewport.1;
        Some(([sx, sy], ndc_z))
    }

    /// 2D UI vertex with exact binary layout parity to `redeemed_hud::UiVertex` and
    /// `force_wheel::WheelVertex` (`pos`, `uv`, `color`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
    pub struct DamageNumberVertex {
        pub pos: [f32; 2],
        pub uv: [f32; 2],
        pub color: [f32; 4],
    }

    /// Zero-copy borrowed view of `redeemed_hud::FontAtlasData` (or any proportional glyph atlas).
    #[derive(Clone, Copy, Debug)]
    pub struct DamageFontRef<'a> {
        pub width: u32,
        pub height: u32,
        pub ul: &'a [[f32; 2]],
        pub lr: &'a [[f32; 2]],
        pub font_height: f32,
    }

    /// Reusable vertex batches emitted by [`build_damage_number_quads`].
    #[derive(Clone, Debug, Default)]
    pub struct DamageQuadBuffers {
        /// Textured font-atlas glyph triangles (used when `DamageFontRef` is provided).
        pub text: Vec<DamageNumberVertex>,
        /// Solid-color 5x7 fallback bitmap triangles (used when `font` is `None`).
        pub fallback_solid: Vec<DamageNumberVertex>,
    }

    impl DamageQuadBuffers {
        pub fn clear(&mut self) {
            self.text.clear();
            self.fallback_solid.clear();
        }

        pub fn total_vertices(&self) -> usize {
            self.text.len() + self.fallback_solid.len()
        }
    }

    /// Emits centered, drop-shadowed 2D glyph quads for every projected floating damage number
    /// into `out` (appending without clearing so callers can batch or clear explicitly).
    pub fn build_damage_number_quads(
        projected: &[ProjectedDamageNumber],
        font: Option<DamageFontRef<'_>>,
        out: &mut DamageQuadBuffers,
    ) {
        for p in projected {
            if p.text.is_empty()
                || !p.screen_pos[0].is_finite()
                || !p.screen_pos[1].is_finite()
                || !p.alpha.is_finite()
                || p.alpha <= 1e-4
                || !p.font_height_px.is_finite()
                || !p.color.iter().all(|c| c.is_finite())
            {
                continue;
            }
            let h = p.font_height_px.clamp(8.0, 96.0);
            let tracking = if p.is_crit { 1.2 } else { 0.6 };
            let width = measure_text_width(&p.text, h, tracking, font);
            let x = p.screen_pos[0] - width * 0.5;
            let y = p.screen_pos[1] - h * 0.5;
            let shadow_off = if p.is_crit { 2.0 } else { 1.5 };
            let shadow_color = [0.04, 0.05, 0.07, (p.alpha * 0.85).clamp(0.0, 1.0)];
            emit_text(out, font, &p.text, x + shadow_off, y + shadow_off, h, shadow_color, tracking);
            emit_text(out, font, &p.text, x, y, h, p.color, tracking);
        }
    }

    fn measure_text_width(
        text: &str,
        height: f32,
        tracking: f32,
        font: Option<DamageFontRef<'_>>,
    ) -> f32 {
        if let Some(fd) = font
            && fd.font_height.is_finite()
            && fd.font_height > 0.0
        {
            let scale = height / fd.font_height;
            let mut width = 0.0_f32;
            for b in text.bytes() {
                if b == b' ' {
                    width += height * 0.34 + tracking;
                    continue;
                }
                let idx = b as usize;
                if idx < fd.ul.len() && idx < fd.lr.len() {
                    let gw = (fd.lr[idx][0] - fd.ul[idx][0]).abs() * fd.width as f32 * scale;
                    width += gw.max(height * 0.26) + tracking;
                } else {
                    width += height * 0.42 + tracking;
                }
            }
            return (width - tracking).max(0.0);
        }
        let cell = (height / 7.0).max(1.0);
        let count = text.len() as f32;
        if count <= 0.0 {
            0.0
        } else {
            count * (cell * 5.8 + tracking) - tracking
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_text(
        out: &mut DamageQuadBuffers,
        font: Option<DamageFontRef<'_>>,
        text: &str,
        x: f32,
        y: f32,
        height: f32,
        color: [f32; 4],
        tracking: f32,
    ) {
        if let Some(fd) = font
            && fd.font_height.is_finite()
            && fd.font_height > 0.0
        {
            let scale = height / fd.font_height;
            let mut pen = x;
            for b in text.bytes() {
                if b == b' ' {
                    pen += height * 0.34 + tracking;
                    continue;
                }
                let idx = b as usize;
                if idx < fd.ul.len() && idx < fd.lr.len() {
                    let ul = fd.ul[idx];
                    let lr = fd.lr[idx];
                    let gw = (lr[0] - ul[0]).abs() * fd.width as f32 * scale;
                    let gh = (ul[1] - lr[1]).abs() * fd.height as f32 * scale;
                    let draw_h = if gh > 1.0 { gh } else { height };
                    push_textured_rect(
                        &mut out.text,
                        [pen, y, gw, draw_h],
                        [ul[0], ul[1], lr[0], lr[1]],
                        color,
                    );
                    pen += gw.max(height * 0.26) + tracking;
                } else {
                    pen += height * 0.42 + tracking;
                }
            }
            return;
        }
        let cell = (height / 7.0).max(1.0);
        let mut pen = x;
        for b in text.bytes() {
            let glyph = bitmap_glyph_5x7(b.to_ascii_uppercase());
            for (row, &bits) in glyph.iter().enumerate() {
                for col in 0..5 {
                    if (bits >> (4 - col)) & 1 != 0 {
                        push_solid_rect(
                            &mut out.fallback_solid,
                            [pen + col as f32 * cell, y + row as f32 * cell, cell, cell],
                            color,
                        );
                    }
                }
            }
            pen += cell * 5.8 + tracking;
        }
    }

    fn push_textured_rect(
        out: &mut Vec<DamageNumberVertex>,
        rect: [f32; 4],
        uv: [f32; 4],
        color: [f32; 4],
    ) {
        let [x, y, w, h] = rect;
        let [u0, v0, u1, v1] = uv;
        let v_tl = DamageNumberVertex { pos: [x, y], uv: [u0, v0], color };
        let v_bl = DamageNumberVertex { pos: [x, y + h], uv: [u0, v1], color };
        let v_br = DamageNumberVertex { pos: [x + w, y + h], uv: [u1, v1], color };
        let v_tr = DamageNumberVertex { pos: [x + w, y], uv: [u1, v0], color };
        out.extend_from_slice(&[v_tl, v_bl, v_br, v_tl, v_br, v_tr]);
    }

    fn push_solid_rect(out: &mut Vec<DamageNumberVertex>, rect: [f32; 4], color: [f32; 4]) {
        push_textured_rect(out, rect, [0.0, 0.0, 1.0, 1.0], color);
    }

    fn bitmap_glyph_5x7(c: u8) -> [u8; 7] {
        match c {
            b'0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
            b'1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
            b'2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
            b'3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
            b'4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
            b'5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
            b'6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
            b'7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
            b'8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
            b'9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
            b'+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
            b'-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
            b'!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
            b'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
            b'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
            b'C' => [0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111],
            b'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
            b'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
            b'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
            b'G' => [0b01111, 0b10000, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
            b'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
            b'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
            b'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
            b'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
            b'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
            b'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
            b'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
            b'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
            b'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
            b'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
            _ => [0; 7],
        }
    }

    pub(crate) fn is_finite_vec3(v: [f32; 3]) -> bool {
        v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
    }

    fn is_valid_viewport(vp: (f32, f32)) -> bool {
        vp.0.is_finite() && vp.1.is_finite() && vp.0 > 0.0 && vp.1 > 0.0
    }

    fn is_finite_mat4(m: &[[f32; 4]; 4]) -> bool {
        m.iter().all(|col| col.iter().all(|v| v.is_finite()))
    }
}

// ============================================================================
// Tier-3 KOTOR II Adapter (Classic tsl-sim, Redeemed Combat & Door/Container Bash)
// ============================================================================

pub mod kotor_adapter {
    use tsl_net::update::Attack as NetAttack;
    use tsl_world::breakable::{Breakable, TYPE_DOOR, TYPE_PLACEABLE};

    use crate::area::ObjectKind;
    use crate::combat_fx::AttackData;
    use crate::damage_numbers::core::{
        CombatCallout, DamageNumberKind, DamageNumberPool, is_finite_vec3,
    };

    // --- Verified Retail KOTOR II SFX ResRefs (all confirmed present in retail chitin.key) ---

    /// Lightsaber vs. metal/plasteel/stone (`weaponsounds.2da` row 1 `Metal0`/`Stone0`).
    pub const SFX_BASH_LIGHTSABER_METAL: &str = "cb_ls_hithard1";
    /// Alternate lightsaber hard impact (`chitin.key`).
    pub const SFX_BASH_LIGHTSABER_METAL_ALT: &str = "cb_ls_hithard2";
    /// Lightsaber vs. wood (`weaponsounds.2da` row 1 `Wood0`).
    pub const SFX_BASH_LIGHTSABER_WOOD: &str = "cb_ls_hitsoft1";
    /// Vibroblade / sword vs. metal/plasteel (`weaponsounds.2da` row 2 `Metal0`).
    pub const SFX_BASH_BLADE_METAL: &str = "cb_ht_blademetal";
    /// Heavy / double-bladed melee weapon vs. metal/plasteel (`weaponsounds.2da` row 3 `Metal0`).
    pub const SFX_BASH_LARGE_BLADE_METAL: &str = "cb_ht_bllrgmetal";
    /// Unarmed strike vs. metal/plasteel (`weaponsounds.2da` row 0 `Metal0`).
    pub const SFX_BASH_UNARMED_METAL: &str = "cb_ht_unarmmetal";
    /// Blaster bolt vs. metal/plasteel (`chitin.key`).
    pub const SFX_BASH_BLASTER_METAL: &str = "cb_ht_blastmetal";
    /// Blade vs. wood (`weaponsounds.2da` row 2 `Wood0`).
    pub const SFX_BASH_BLADE_WOOD: &str = "cb_ht_bladeleth1";
    /// Unarmed vs. wood (`weaponsounds.2da` row 0 `Wood0`).
    pub const SFX_BASH_UNARMED_WOOD: &str = "cb_ht_unarmleth1";
    /// Blade vs. stone (`weaponsounds.2da` row 2 `Stone0`).
    pub const SFX_BASH_BLADE_STONE: &str = "cb_ht_bladestne";
    /// Unarmed vs. stone (`weaponsounds.2da` row 0 `Stone0`).
    pub const SFX_BASH_UNARMED_STONE: &str = "cb_ht_unarmstne";
    /// Locked metal/plasteel door/container rattle (`placeableobjsnds.2da` `Locked`).
    pub const SFX_LOCKED_METAL_RATTLE: &str = "dr_metal_lock";
    /// Locked wooden door/container rattle (`placeableobjsnds.2da` `Locked`).
    pub const SFX_LOCKED_WOOD_RATTLE: &str = "dr_wood_lock";
    /// Locked stone door/container rattle (`placeableobjsnds.2da` `Locked`).
    pub const SFX_LOCKED_STONE_RATTLE: &str = "dr_stone_lock";

    /// Retail KOTOR II door bash impact VFX row IDs (`combat_fx.rs`: `0xfa3`, `0xfab`).
    pub const DOOR_BASH_VFX_IDS: [u16; 2] = [0xfa3, 0xfab];

    /// World-space vertical anchor offset above a creature's feet for overhead combat readouts.
    pub const CREATURE_POPUP_Z_OFFSET: f32 = 1.85;
    /// World-space vertical anchor offset for door impact centers when `lookathook` is absent.
    pub const DOOR_IMPACT_Z_OFFSET: f32 = 1.15;
    /// World-space vertical anchor offset for placeable/container centers when `lookathook` is absent.
    pub const PLACEABLE_IMPACT_Z_OFFSET: f32 = 0.65;

    /// Target material derived from `placeableobjsnds.2da` `ArmorType` (defaults to `Metal`
    /// for plasteel footlockers, bulkhead doors, and metal security chests).
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub enum BashMaterial {
        #[default]
        Metal,
        Wood,
        Stone,
    }

    impl BashMaterial {
        /// Maps a `placeableobjsnds.2da` `armortype` cell string to a [`BashMaterial`].
        pub fn from_armor_type(armor_type: &str) -> Self {
            match armor_type.trim().to_ascii_lowercase().as_str() {
                "wood" => Self::Wood,
                "stone" => Self::Stone,
                _ => Self::Metal,
            }
        }
    }

    /// Coarse attacker weapon category selecting authentic KOTOR II bash impact SFX.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub enum BashWeaponClass {
        Lightsaber,
        #[default]
        Blade,
        HeavyBlade,
        Unarmed,
        Blaster,
    }

    impl BashWeaponClass {
        /// Resolves a [`BashWeaponClass`] from KOTOR II `baseitems.2da` row, `WeaponMatType`, and ranged flag.
        pub fn from_base_item(base_item: Option<u32>, weapon_mat_type: u32, is_ranged: bool) -> Self {
            if is_ranged {
                return Self::Blaster;
            }
            if let Some(bi) = base_item
                && tsl_audio::combat::is_lightsaber(bi)
            {
                return Self::Lightsaber;
            }
            match weapon_mat_type {
                0 => Self::Unarmed,
                1 => Self::Lightsaber,
                2 => Self::Blade,
                3 => Self::HeavyBlade,
                _ if base_item.is_none() => Self::Unarmed,
                _ => Self::Blade,
            }
        }
    }

    /// Resolves a verified retail KOTOR II bash impact SFX ResRef for `(weapon, material, hit_seq)`.
    pub fn resolve_bash_sfx(
        weapon: BashWeaponClass,
        material: BashMaterial,
        hit_seq: u32,
        plot_invulnerable: bool,
    ) -> &'static str {
        if plot_invulnerable {
            return match material {
                BashMaterial::Metal => SFX_LOCKED_METAL_RATTLE,
                BashMaterial::Wood => SFX_LOCKED_WOOD_RATTLE,
                BashMaterial::Stone => SFX_LOCKED_STONE_RATTLE,
            };
        }
        match (weapon, material) {
            (BashWeaponClass::Lightsaber, BashMaterial::Wood) => SFX_BASH_LIGHTSABER_WOOD,
            (BashWeaponClass::Lightsaber, BashMaterial::Metal | BashMaterial::Stone) => {
                if hit_seq & 1 == 0 {
                    SFX_BASH_LIGHTSABER_METAL
                } else {
                    SFX_BASH_LIGHTSABER_METAL_ALT
                }
            }
            (BashWeaponClass::HeavyBlade, BashMaterial::Metal) => SFX_BASH_LARGE_BLADE_METAL,
            (BashWeaponClass::Blade, BashMaterial::Metal) => SFX_BASH_BLADE_METAL,
            (BashWeaponClass::Unarmed, BashMaterial::Metal) => SFX_BASH_UNARMED_METAL,
            (BashWeaponClass::Blaster, _) => SFX_BASH_BLASTER_METAL,
            (BashWeaponClass::Blade | BashWeaponClass::HeavyBlade, BashMaterial::Wood) => {
                SFX_BASH_BLADE_WOOD
            }
            (BashWeaponClass::Unarmed, BashMaterial::Wood) => SFX_BASH_UNARMED_WOOD,
            (BashWeaponClass::Blade | BashWeaponClass::HeavyBlade, BashMaterial::Stone) => {
                SFX_BASH_BLADE_STONE
            }
            (BashWeaponClass::Unarmed, BashMaterial::Stone) => SFX_BASH_UNARMED_STONE,
        }
    }

    /// Input describing an `AttackObject` bash strike against a locked door or container placeable.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct BashAttackInput {
        pub attacker_id: u32,
        pub attacker_pos: [f32; 3],
        pub target_id: u32,
        pub target_kind: ObjectKind,
        pub target_pos: [f32; 3],
        /// Optional exact impact point (e.g. door `lookathook` node world position).
        pub hit_point: Option<[f32; 3]>,
        pub raw_damage: i32,
        pub hardness: u8,
        pub is_crit: bool,
        pub hp_before: i32,
        pub max_hp: i32,
        pub plot_invulnerable: bool,
        pub min_one_hp: bool,
        pub material: BashMaterial,
        pub weapon: BashWeaponClass,
        pub hit_seq: u32,
    }

    /// Complete visual, audio, and HUD feedback payload for a locked door or container bash hit.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct BashFeedbackPlan {
        pub target_id: u32,
        pub target_kind: ObjectKind,
        pub damage_applied: i32,
        pub absorbed_by_hardness: bool,
        pub broke_open: bool,
        pub hp_after: i32,
        pub max_hp: i32,
        /// Remaining target HP ratio (`hp_after / max_hp`) in `[0.0, 1.0]` for HUD HP bar feedback.
        pub hp_ratio_after: f32,
        /// Signals the renderer to play a visible weapon-swing animation on the basher.
        pub trigger_weapon_swing: bool,
        /// World-space impact spark emission origin.
        pub spark_origin: [f32; 3],
        /// Unit surface normal pointing from the door/container back toward the attacker.
        pub spark_normal: [f32; 3],
        /// Impact spark intensity multiplier (`1.45` crit, `1.0` hit, `0.65` hardness resist).
        pub spark_intensity: f32,
        /// Retail KOTOR II fire-and-forget impact VFX IDs (`[0xfa3, 0xfab]`).
        pub vfx_ids: [u16; 2],
        /// Verified retail KOTOR II metal/wood/stone bash clang SFX ResRef (present in `chitin.key`).
        pub sfx_resref: &'static str,
        /// Subtle pitch variance (`0.08`) so consecutive bashes sound dynamic.
        pub sfx_pitch_variance: f32,
        /// Pool ID of the emitted floating damage number (or `RESIST` callout), if pool is enabled.
        pub spawned_number_id: Option<u64>,
    }

    /// Builds a [`BashAttackInput`] directly from a Classic `tsl-world` [`Breakable`] door or container.
    #[allow(clippy::too_many_arguments)]
    pub fn bash_input_from_breakable(
        attacker_id: u32,
        attacker_pos: [f32; 3],
        target_id: u32,
        breakable: &Breakable,
        hit_point: Option<[f32; 3]>,
        raw_damage: i32,
        is_crit: bool,
        material: BashMaterial,
        weapon: BashWeaponClass,
        hit_seq: u32,
    ) -> Option<BashAttackInput> {
        let target_kind = match breakable.kind {
            TYPE_DOOR => ObjectKind::Door,
            TYPE_PLACEABLE => ObjectKind::Placeable,
            _ => return None,
        };
        let hp_before = breakable.hit_points.saturating_add(breakable.bonus_hit_points);
        Some(BashAttackInput {
            attacker_id,
            attacker_pos,
            target_id,
            target_kind,
            target_pos: breakable.position,
            hit_point,
            raw_damage,
            hardness: breakable.hardness,
            is_crit,
            hp_before,
            max_hp: breakable.max_hit_points.max(1),
            plot_invulnerable: breakable.plot != 0,
            min_one_hp: breakable.min_one_hp != 0,
            material,
            weapon,
            hit_seq,
        })
    }

    /// Solves complete door/container bash feedback and emits the floating damage number (or
    /// `RESIST` callout when hardness or plot invulnerability absorbs the strike) into `pool`.
    pub fn solve_bash_feedback(
        pool: &mut DamageNumberPool,
        input: &BashAttackInput,
    ) -> Option<BashFeedbackPlan> {
        if !matches!(input.target_kind, ObjectKind::Door | ObjectKind::Placeable) {
            return None;
        }
        if !is_finite_vec3(input.target_pos) || !is_finite_vec3(input.attacker_pos) {
            return None;
        }
        let raw = input.raw_damage.max(0);
        let effective_damage = if input.plot_invulnerable {
            0
        } else {
            (raw - i32::from(input.hardness)).max(0)
        };
        let absorbed_by_hardness = input.plot_invulnerable || (raw > 0 && effective_damage == 0);
        let max_hp = input.max_hp.max(1);
        let hp_before = input.hp_before.max(0);
        let hp_after = if input.plot_invulnerable {
            hp_before.max(1)
        } else if input.min_one_hp {
            (hp_before - effective_damage).max(1)
        } else {
            (hp_before - effective_damage).max(0)
        };
        let broke_open =
            !input.plot_invulnerable && !input.min_one_hp && hp_before > 0 && hp_after == 0;
        let hp_ratio_after = (hp_after as f32 / max_hp as f32).clamp(0.0, 1.0);

        let default_z_lift = match input.target_kind {
            ObjectKind::Door => DOOR_IMPACT_Z_OFFSET,
            ObjectKind::Placeable => PLACEABLE_IMPACT_Z_OFFSET,
            _ => 0.85,
        };
        let spark_origin = match input.hit_point {
            Some(pt) if is_finite_vec3(pt) => pt,
            _ => [
                input.target_pos[0],
                input.target_pos[1],
                input.target_pos[2] + default_z_lift,
            ],
        };
        let spark_normal = outward_spark_normal(input.target_pos, input.attacker_pos);
        let spark_intensity = if effective_damage > 0 && input.is_crit {
            1.45
        } else if effective_damage > 0 {
            1.0
        } else {
            0.65
        };
        let sfx_resref = resolve_bash_sfx(
            input.weapon,
            input.material,
            input.hit_seq,
            input.plot_invulnerable,
        );
        let popup_anchor = [spark_origin[0], spark_origin[1], spark_origin[2] + 0.35];
        let (kind, amount) = if effective_damage > 0 {
            if input.is_crit {
                (DamageNumberKind::CriticalHit, effective_damage)
            } else {
                (DamageNumberKind::NormalDamage, effective_damage)
            }
        } else {
            (DamageNumberKind::Callout(CombatCallout::Resist), 0)
        };
        let spawned_number_id = pool.spawn(popup_anchor, kind, amount, Some(input.target_id));

        Some(BashFeedbackPlan {
            target_id: input.target_id,
            target_kind: input.target_kind,
            damage_applied: effective_damage,
            absorbed_by_hardness,
            broke_open,
            hp_after,
            max_hp,
            hp_ratio_after,
            trigger_weapon_swing: true,
            spark_origin,
            spark_normal,
            spark_intensity,
            vfx_ids: DOOR_BASH_VFX_IDS,
            sfx_resref,
            sfx_pitch_variance: 0.08,
            spawned_number_id,
        })
    }

    /// Ingests a Classic `tsl-render` [`AttackData`] delivery (from `tsl-sim` / `combat_fx.rs`)
    /// into `pool`, mapping vanilla result codes (`1/3/5` hit, `2` crit, `4/6` miss, `8..=10`
    /// parry/deflect) and zero-damage resistance to crisp floating readouts.
    pub fn ingest_classic_attack(
        pool: &mut DamageNumberPool,
        attack: &AttackData,
        target_world_feet: [f32; 3],
        target_is_player: bool,
    ) -> Option<u64> {
        if !is_finite_vec3(target_world_feet) {
            return None;
        }
        let anchor = [
            target_world_feet[0],
            target_world_feet[1],
            target_world_feet[2] + CREATURE_POPUP_Z_OFFSET,
        ];
        let dmg = i32::from(attack.damage);
        let (kind, amount) = match attack.result {
            1 | 2 | 3 | 5 => {
                if dmg <= 0 {
                    (DamageNumberKind::Callout(CombatCallout::Resist), 0)
                } else if target_is_player {
                    (DamageNumberKind::PlayerDamageTaken, dmg)
                } else if attack.result == 2 {
                    (DamageNumberKind::CriticalHit, dmg)
                } else {
                    (DamageNumberKind::NormalDamage, dmg)
                }
            }
            4 | 6 => (DamageNumberKind::Callout(CombatCallout::Miss), 0),
            8..=10 => {
                let callout = if attack.ranged != 0 {
                    CombatCallout::Deflect
                } else {
                    CombatCallout::Parry
                };
                (DamageNumberKind::Callout(callout), 0)
            }
            _ => return None,
        };
        pool.spawn(anchor, kind, amount, Some(attack.target))
    }

    /// Ingests a Classic `tsl-net` [`NetAttack`] directly from a `ClientRound` update.
    pub fn ingest_classic_net_attack(
        pool: &mut DamageNumberPool,
        attacker: u32,
        attack: &NetAttack,
        target_world_feet: [f32; 3],
        target_is_player: bool,
    ) -> Option<u64> {
        let data = AttackData::from_update(
            attacker,
            attack.target.server().raw(),
            attack.w12,
            attack.w14,
            attack.w08,
            attack.b5c,
            attack.w64,
            attack.damage,
            attack.b40,
            attack.b48,
            attack.b3a,
        );
        ingest_classic_attack(pool, &data, target_world_feet, target_is_player)
    }

    /// Ingests a Classic Force power damage / save / resistance resolution into `pool`.
    pub fn ingest_classic_force_effect(
        pool: &mut DamageNumberPool,
        target_id: u32,
        target_world_feet: [f32; 3],
        damage: i32,
        saved: bool,
        resisted: bool,
        target_is_player: bool,
    ) -> Option<u64> {
        if !is_finite_vec3(target_world_feet) {
            return None;
        }
        let anchor = [
            target_world_feet[0],
            target_world_feet[1],
            target_world_feet[2] + CREATURE_POPUP_Z_OFFSET,
        ];
        if resisted {
            return pool.spawn(
                anchor,
                DamageNumberKind::Callout(CombatCallout::Resist),
                0,
                Some(target_id),
            );
        }
        if saved {
            let saved_id = pool.spawn(
                anchor,
                DamageNumberKind::Callout(CombatCallout::Saved),
                0,
                Some(target_id),
            );
            if damage <= 0 {
                return saved_id;
            }
        }
        if damage <= 0 {
            return None;
        }
        let kind = if target_is_player {
            DamageNumberKind::PlayerDamageTaken
        } else {
            DamageNumberKind::ForceDamage
        };
        pool.spawn(anchor, kind, damage, Some(target_id))
    }

    /// Ingests a Classic or Force heal into `pool` (`"+32"` emerald).
    pub fn ingest_classic_heal(
        pool: &mut DamageNumberPool,
        target_id: u32,
        target_world_feet: [f32; 3],
        amount: i32,
    ) -> Option<u64> {
        if amount <= 0 || !is_finite_vec3(target_world_feet) {
            return None;
        }
        let anchor = [
            target_world_feet[0],
            target_world_feet[1],
            target_world_feet[2] + CREATURE_POPUP_Z_OFFSET,
        ];
        pool.spawn(anchor, DamageNumberKind::Heal, amount, Some(target_id))
    }

    /// Bridges vanilla `floaty::note` (`kind = 0` damage, `1` heal, `2` miss/saved) into `pool`.
    pub fn ingest_classic_floaty_kind(
        pool: &mut DamageNumberPool,
        object_id: u32,
        world_pos: [f32; 3],
        floaty_kind: u8,
        value: i32,
        target_is_player: bool,
    ) -> Option<u64> {
        if !is_finite_vec3(world_pos) {
            return None;
        }
        match floaty_kind {
            0 => {
                let mag = value.saturating_abs();
                if mag == 0 {
                    pool.spawn(
                        world_pos,
                        DamageNumberKind::Callout(CombatCallout::Resist),
                        0,
                        Some(object_id),
                    )
                } else {
                    let kind = if target_is_player {
                        DamageNumberKind::PlayerDamageTaken
                    } else {
                        DamageNumberKind::NormalDamage
                    };
                    pool.spawn(world_pos, kind, mag, Some(object_id))
                }
            }
            1 => {
                let mag = value.saturating_abs();
                (mag > 0).then(|| pool.spawn(world_pos, DamageNumberKind::Heal, mag, Some(object_id))).flatten()
            }
            2 => pool.spawn(
                world_pos,
                DamageNumberKind::Callout(CombatCallout::Miss),
                0,
                Some(object_id),
            ),
            5 => pool.spawn(
                world_pos,
                DamageNumberKind::Callout(CombatCallout::Saved),
                0,
                Some(object_id),
            ),
            6 => pool.spawn(
                world_pos,
                DamageNumberKind::Callout(CombatCallout::Resist),
                0,
                Some(object_id),
            ),
            _ => None,
        }
    }

    /// Action-combat event payload bridging Redeemed Combat hits, crits, Force powers, heals,
    /// hazards, and combat callouts into [`DamageNumberPool`].
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct RedeemedCombatHit {
        pub target_id: Option<u32>,
        pub world_pos: [f32; 3],
        pub damage: i32,
        pub is_crit: bool,
        pub is_force: bool,
        pub is_heal: bool,
        pub is_player_victim: bool,
        pub callout: Option<CombatCallout>,
    }

    /// Ingests a Redeemed Action Combat hit/heal/callout into `pool`.
    pub fn ingest_redeemed_hit(
        pool: &mut DamageNumberPool,
        hit: &RedeemedCombatHit,
    ) -> Option<u64> {
        if !is_finite_vec3(hit.world_pos) {
            return None;
        }
        if let Some(callout) = hit.callout {
            return pool.spawn(
                hit.world_pos,
                DamageNumberKind::Callout(callout),
                0,
                hit.target_id,
            );
        }
        if hit.is_heal {
            let mag = hit.damage.saturating_abs();
            if mag <= 0 {
                return None;
            }
            return pool.spawn(hit.world_pos, DamageNumberKind::Heal, mag, hit.target_id);
        }
        let mag = hit.damage.saturating_abs();
        if mag == 0 {
            return pool.spawn(
                hit.world_pos,
                DamageNumberKind::Callout(CombatCallout::Resist),
                0,
                hit.target_id,
            );
        }
        let kind = if hit.is_player_victim {
            DamageNumberKind::PlayerDamageTaken
        } else if hit.is_crit {
            DamageNumberKind::CriticalHit
        } else if hit.is_force {
            DamageNumberKind::ForceDamage
        } else {
            DamageNumberKind::NormalDamage
        };
        pool.spawn(hit.world_pos, kind, mag, hit.target_id)
    }

    fn outward_spark_normal(target_pos: [f32; 3], attacker_pos: [f32; 3]) -> [f32; 3] {
        let dx = attacker_pos[0] - target_pos[0];
        let dy = attacker_pos[1] - target_pos[1];
        let horiz_len = (dx * dx + dy * dy).sqrt();
        let (nx, ny) = if horiz_len > 1e-4 {
            (dx / horiz_len, dy / horiz_len)
        } else {
            (0.0, 1.0)
        };
        let nz = 0.25_f32;
        let len = (nx * nx + ny * ny + nz * nz).sqrt();
        [nx / len, ny / len, nz / len]
    }
}

// ============================================================================
// Exhaustive Unit Tests (Projection, Anti-Stacking, Lifecycle, Palette, Bash)
// ============================================================================

#[cfg(test)]
mod tests {
    use glam::{Mat4, Vec3};
    use tsl_net::ids::{ClientId, ServerId};
    use tsl_net::update::Attack as NetAttack;
    use tsl_world::breakable::{Breakable, TYPE_DOOR, TYPE_PLACEABLE};

    use super::core::*;
    use super::kotor_adapter::*;
    use crate::area::ObjectKind;
    use crate::combat_fx::AttackData;

    fn test_view_proj(eye: Vec3, target: Vec3) -> [[f32; 4]; 4] {
        let view = Mat4::look_at_rh(eye, target, Vec3::Z);
        let proj = Mat4::perspective_rh(60.0_f32.to_radians(), 16.0 / 9.0, 0.1, 200.0);
        (proj * view).to_cols_array_2d()
    }

    #[test]
    fn ascii_formatting_and_distinct_kotor_palette_match_spec() {
        assert_eq!(DamageNumberKind::NormalDamage.format_text(14), "14");
        assert_eq!(DamageNumberKind::CriticalHit.format_text(34), "34!");
        assert_eq!(DamageNumberKind::ForceDamage.format_text(28), "28");
        assert_eq!(DamageNumberKind::Heal.format_text(32), "+32");
        assert_eq!(DamageNumberKind::PlayerDamageTaken.format_text(18), "-18");
        assert_eq!(DamageNumberKind::PlayerDamageTaken.format_text(-18), "-18");
        assert_eq!(DamageNumberKind::Callout(CombatCallout::Miss).format_text(0), "MISS");
        assert_eq!(DamageNumberKind::Callout(CombatCallout::Parry).format_text(0), "PARRY");
        assert_eq!(DamageNumberKind::Callout(CombatCallout::Deflect).format_text(0), "DEFLECT");
        assert_eq!(DamageNumberKind::Callout(CombatCallout::Saved).format_text(0), "SAVED");
        assert_eq!(DamageNumberKind::Callout(CombatCallout::Resist).format_text(0), "RESIST");
        assert_eq!(DamageNumberKind::Callout(CombatCallout::Stagger).format_text(0), "STAGGER");
        assert_eq!(DamageNumberKind::Callout(CombatCallout::BashHit).format_text(0), "BASH");

        // All formatted strings must be strictly 7-bit ASCII.
        for kind in [
            DamageNumberKind::NormalDamage,
            DamageNumberKind::CriticalHit,
            DamageNumberKind::ForceDamage,
            DamageNumberKind::Heal,
            DamageNumberKind::PlayerDamageTaken,
            DamageNumberKind::Callout(CombatCallout::Miss),
            DamageNumberKind::Callout(CombatCallout::Parry),
            DamageNumberKind::Callout(CombatCallout::Deflect),
            DamageNumberKind::Callout(CombatCallout::Saved),
            DamageNumberKind::Callout(CombatCallout::Resist),
            DamageNumberKind::Callout(CombatCallout::Stagger),
        ] {
            assert!(kind.format_text(42).is_ascii());
        }

        // Distinct palette channels: Crit gold, Force violet-cyan, Heal emerald, Taken crimson.
        let norm = DamageNumberKind::NormalDamage.color_rgba();
        let crit = DamageNumberKind::CriticalHit.color_rgba();
        let force = DamageNumberKind::ForceDamage.color_rgba();
        let heal = DamageNumberKind::Heal.color_rgba();
        let taken = DamageNumberKind::PlayerDamageTaken.color_rgba();
        assert_ne!(norm, crit);
        assert!(crit[0] > 0.9 && crit[1] > 0.7 && crit[2] < 0.3, "crit should be bold gold");
        assert!(force[2] > force[0] && force[1] > 0.6, "force should be violet-cyan");
        assert!(heal[1] > 0.85 && heal[1] > heal[0] && heal[1] > heal[2], "heal should be emerald");
        assert!(taken[0] > 0.9 && taken[1] < 0.35 && taken[2] < 0.35, "taken should be crimson");
    }

    #[test]
    fn projection_centers_in_front_and_culls_behind_and_offscreen() {
        let vp = test_view_proj(Vec3::new(0.0, -8.0, 2.0), Vec3::new(0.0, 0.0, 2.0));
        let viewport = (1280.0, 720.0);

        // Directly ahead at camera target: projects to viewport center.
        let (center, depth) = project_world_to_screen([0.0, 0.0, 2.0], &vp, viewport)
            .expect("target in front of camera must project");
        assert!((center[0] - 640.0).abs() < 1.0, "expected center x, got {}", center[0]);
        assert!((center[1] - 360.0).abs() < 1.0, "expected center y, got {}", center[1]);
        assert!((0.0..=1.0).contains(&depth));

        // Behind camera (clip_w <= 1e-4): must be culled.
        assert!(
            project_world_to_screen([0.0, -15.0, 2.0], &vp, viewport).is_none(),
            "point behind camera must be culled"
        );
        // Directly on camera eye (clip_w ~ 0): must be culled.
        assert!(project_world_to_screen([0.0, -8.0, 2.0], &vp, viewport).is_none());
        // Far off to the side (outside frustum NDC bounds): must be culled.
        assert!(project_world_to_screen([120.0, 0.0, 2.0], &vp, viewport).is_none());
        // Beyond far plane (> 200 m): must be culled.
        assert!(project_world_to_screen([0.0, 250.0, 2.0], &vp, viewport).is_none());
    }

    #[test]
    fn anti_stacking_separates_rapid_flurry_and_dual_wield_burst_hits() {
        let vp = test_view_proj(Vec3::new(0.0, -8.0, 2.0), Vec3::new(0.0, 0.0, 2.0));
        let viewport = (1280.0, 720.0);
        let mut pool = DamageNumberPool::new();
        let anchor = [0.0, 0.0, 2.0];

        // Simulate a 5-hit Master Flurry + Dual-Wield burst landing at the exact same world anchor.
        for (i, dmg) in [14, 19, 34, 12, 22].into_iter().enumerate() {
            let kind = if i == 2 {
                DamageNumberKind::CriticalHit
            } else {
                DamageNumberKind::NormalDamage
            };
            pool.spawn(anchor, kind, dmg, Some(0x1001)).expect("spawn");
        }
        let projected = pool.project_all(&vp, viewport);
        assert_eq!(projected.len(), 5);

        // Verify every pair of simultaneous burst hits is separated by >= 24 px on screen!
        for i in 0..projected.len() {
            for j in (i + 1)..projected.len() {
                let dx = projected[i].screen_pos[0] - projected[j].screen_pos[0];
                let dy = projected[i].screen_pos[1] - projected[j].screen_pos[1];
                let dist = (dx * dx + dy * dy).sqrt();
                assert!(
                    dist >= 24.0,
                    "burst hits {} ({:?}) and {} ({:?}) overlapped: dist={dist:.2}px",
                    projected[i].text,
                    projected[i].screen_pos,
                    projected[j].text,
                    projected[j].screen_pos
                );
            }
        }
        // Crit should sort last so it renders on top of normal damage numbers.
        assert!(projected.last().unwrap().is_crit);
    }

    #[test]
    fn pop_scale_upward_rise_and_final_35_percent_alpha_fade_lifecycle() {
        let mut pool = DamageNumberPool::new();
        pool.spawn([0.0, 0.0, 2.0], DamageNumberKind::NormalDamage, 14, Some(1));
        pool.spawn([2.0, 0.0, 2.0], DamageNumberKind::CriticalHit, 34, Some(2));

        // Frame 0: peak impact overshoot scale (1.35x normal, 1.65x crit), full opacity.
        let norm0 = &pool.entries()[0];
        let crit0 = &pool.entries()[1];
        assert!((norm0.current_scale() - 1.35).abs() < 1e-4);
        assert!((crit0.current_scale() - 1.65).abs() < 1e-4);
        assert_eq!(norm0.current_alpha(), 1.0);
        assert_eq!(norm0.current_rise_px(), 0.0);

        // After 0.25 s: pop scales settled (1.0x normal, 1.25x crit), still full alpha (< 65%), rising.
        pool.update(0.25);
        let norm_mid = &pool.entries()[0];
        let crit_mid = &pool.entries()[1];
        assert!((norm_mid.current_scale() - 1.00).abs() < 1e-4);
        assert!((crit_mid.current_scale() - 1.25).abs() < 1e-4);
        assert_eq!(norm_mid.current_alpha(), 1.0);
        let rise_mid = norm_mid.current_rise_px();
        assert!(rise_mid > 10.0, "expected upward rise, got {rise_mid}");

        // After +0.55 s (total 0.80 s on 0.95 s normal = 84% lifetime -> fading in final 35%!).
        pool.update(0.55);
        let norm_fade = &pool.entries()[0];
        assert!(
            norm_fade.current_alpha() > 0.0 && norm_fade.current_alpha() < 0.5,
            "expected smooth fade in final 35%, got {}",
            norm_fade.current_alpha()
        );
        assert!(norm_fade.current_rise_px() > rise_mid);

        // After +0.20 s (total 1.00 s): normal expired (0.95 s), crit still alive (1.25 s).
        pool.update(0.20);
        assert_eq!(pool.len(), 1);
        assert_eq!(pool.entries()[0].kind, DamageNumberKind::CriticalHit);

        // After +0.30 s (total 1.30 s): crit expired cleanly too.
        pool.update(0.30);
        assert!(pool.is_empty());
    }

    #[test]
    fn pool_capacity_evicts_oldest_under_stress_and_respects_enabled_toggle() {
        let mut pool = DamageNumberPool::with_capacity(8);
        for i in 0..40 {
            pool.update(0.01);
            pool.spawn([i as f32 * 0.2, 0.0, 1.5], DamageNumberKind::NormalDamage, i + 1, Some(i as u32));
            assert!(pool.len() <= 8, "pool exceeded bounded capacity");
        }
        assert_eq!(pool.len(), 8);
        // Oldest entries were evicted; the newest 8 remain.
        assert_eq!(pool.entries().last().unwrap().amount, 40);
        assert!(pool.entries().iter().all(|e| e.amount >= 33));

        // Disabling clears active numbers and suppresses new spawns & projections.
        pool.set_enabled(false);
        assert!(!pool.is_enabled());
        assert!(pool.is_empty());
        assert!(pool.spawn([0.0, 0.0, 1.5], DamageNumberKind::CriticalHit, 99, Some(1)).is_none());
        let vp = test_view_proj(Vec3::new(0.0, -8.0, 2.0), Vec3::new(0.0, 0.0, 2.0));
        assert!(pool.project_all(&vp, (1280.0, 720.0)).is_empty());
    }

    #[test]
    fn nan_inf_and_non_positive_dt_are_completely_safe() {
        let mut pool = DamageNumberPool::new();
        assert!(pool.spawn([f32::NAN, 0.0, 1.0], DamageNumberKind::NormalDamage, 10, None).is_none());
        assert!(pool.spawn([0.0, f32::INFINITY, 1.0], DamageNumberKind::Heal, 10, None).is_none());
        assert!(pool.spawn([0.0, 0.0, f32::NEG_INFINITY], DamageNumberKind::ForceDamage, 10, None).is_none());
        assert!(pool.is_empty());

        pool.spawn([0.0, 0.0, 2.0], DamageNumberKind::NormalDamage, 25, Some(7)).expect("valid");
        pool.update(0.0);
        pool.update(-0.5);
        pool.update(f32::NAN);
        pool.update(f32::INFINITY);
        assert_eq!(pool.len(), 1);
        assert_eq!(pool.entries()[0].age_s, 0.0);

        let vp = test_view_proj(Vec3::new(0.0, -8.0, 2.0), Vec3::new(0.0, 0.0, 2.0));
        assert!(pool.project_all(&vp, (0.0, 720.0)).is_empty());
        assert!(pool.project_all(&vp, (1280.0, -10.0)).is_empty());
        assert!(pool.project_all(&vp, (f32::NAN, 720.0)).is_empty());
        let bad_mat = [[f32::NAN; 4]; 4];
        assert!(pool.project_all(&bad_mat, (1280.0, 720.0)).is_empty());

        // Direct build_damage_number_quads NaN/Inf resilience: corrupted ProjectedDamageNumber
        // entries must be skipped completely (0 vertices emitted), and non-finite font_height
        // must cleanly fall back to finite bitmap geometry.
        let valid_p = ProjectedDamageNumber {
            id: 1,
            kind: DamageNumberKind::NormalDamage,
            text: "14".to_string(),
            screen_pos: [640.0, 360.0],
            depth_ndc: 0.5,
            scale: 1.0,
            font_height_px: 20.0,
            alpha: 1.0,
            color: [1.0, 0.9, 0.7, 1.0],
            is_crit: false,
        };
        let bad_projected = [
            ProjectedDamageNumber { screen_pos: [f32::NAN, 360.0], ..valid_p.clone() },
            ProjectedDamageNumber { screen_pos: [640.0, f32::INFINITY], ..valid_p.clone() },
            ProjectedDamageNumber { alpha: f32::NAN, ..valid_p.clone() },
            ProjectedDamageNumber { alpha: f32::INFINITY, ..valid_p.clone() },
            ProjectedDamageNumber { font_height_px: f32::INFINITY, ..valid_p.clone() },
            ProjectedDamageNumber { color: [1.0, f32::NAN, 0.7, 1.0], ..valid_p.clone() },
            ProjectedDamageNumber { color: [1.0, 0.9, 0.7, f32::NEG_INFINITY], ..valid_p.clone() },
        ];
        let mut quad_buf = DamageQuadBuffers::default();
        build_damage_number_quads(&bad_projected, None, &mut quad_buf);
        assert_eq!(quad_buf.total_vertices(), 0);

        let ul = vec![[0.0, 0.25]; 128];
        let lr = vec![[0.125, 0.0]; 128];
        for bad_fh in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let bad_font = DamageFontRef {
                width: 256,
                height: 256,
                ul: &ul,
                lr: &lr,
                font_height: bad_fh,
            };
            quad_buf.clear();
            build_damage_number_quads(&bad_projected, Some(bad_font), &mut quad_buf);
            assert_eq!(quad_buf.total_vertices(), 0);

            quad_buf.clear();
            build_damage_number_quads(&[valid_p.clone()], Some(bad_font), &mut quad_buf);
            assert!(quad_buf.text.is_empty());
            assert!(quad_buf.fallback_solid.len() >= 6);
            assert!(quad_buf.fallback_solid.iter().all(|v| {
                v.pos.iter().all(|f| f.is_finite())
                    && v.uv.iter().all(|f| f.is_finite())
                    && v.color.iter().all(|f| f.is_finite())
            }));
        }
    }

    #[test]
    fn door_and_container_bash_emits_damage_sparks_retail_sfx_hp_ratio_and_hardness_resist() {
        let mut pool = DamageNumberPool::new();

        // 1. Locked plasteel door with hardness 5 struck by Lightsaber for 22 raw damage (crit).
        let door = Breakable {
            kind: TYPE_DOOR,
            position: [4.0, 10.0, 0.0],
            area: 1,
            plot: 0,
            hit_points: 40,
            max_hit_points: 40,
            bonus_hit_points: 0,
            min_one_hp: 0,
            open_state: 0,
            locked: 1,
            animation: 0x2726,
            hardness: 5,
            open_on_bash: false,
        };
        let input = bash_input_from_breakable(
            1,
            [4.0, 8.0, 0.0],
            0x2001,
            &door,
            Some([4.0, 9.8, 1.3]),
            22,
            true,
            BashMaterial::from_armor_type("metal"),
            BashWeaponClass::from_base_item(Some(tsl_audio::combat::BASE_ITEM_LIGHTSABER), 1, false),
            0,
        )
        .expect("door breakable input");
        let plan = solve_bash_feedback(&mut pool, &input).expect("door bash plan");
        assert_eq!(plan.target_kind, ObjectKind::Door);
        assert_eq!(plan.damage_applied, 17);
        assert!(!plan.absorbed_by_hardness);
        assert!(!plan.broke_open);
        assert_eq!(plan.hp_after, 23);
        assert!((plan.hp_ratio_after - 23.0 / 40.0).abs() < 1e-5);
        assert!(plan.trigger_weapon_swing);
        assert_eq!(plan.spark_origin, [4.0, 9.8, 1.3]);
        // Normal points from door (y=10) back toward attacker (y=8), so ny < 0.
        assert!(plan.spark_normal[1] < -0.9);
        assert_eq!(plan.sfx_resref, SFX_BASH_LIGHTSABER_METAL);
        assert_eq!(plan.vfx_ids, DOOR_BASH_VFX_IDS);
        assert!(plan.spawned_number_id.is_some());
        assert_eq!(pool.entries().last().unwrap().text, "17!");
        assert_eq!(pool.entries().last().unwrap().kind, DamageNumberKind::CriticalHit);

        // 2. Locked metal footlocker (Placeable) with hardness 15 struck by Vibroblade for 10 raw:
        //    hardness absorbs full strike -> emits RESIST callout + real metal clang SFX + 100% HP intact!
        let chest = Breakable {
            kind: TYPE_PLACEABLE,
            position: [1.0, 3.0, 0.0],
            area: 1,
            plot: 0,
            hit_points: 20,
            max_hit_points: 20,
            bonus_hit_points: 0,
            min_one_hp: 0,
            open_state: 0,
            locked: 1,
            animation: 0,
            hardness: 15,
            open_on_bash: true,
        };
        let hard_hit = bash_input_from_breakable(
            1,
            [1.0, 1.5, 0.0],
            0x3002,
            &chest,
            None,
            10,
            false,
            BashMaterial::Metal,
            BashWeaponClass::Blade,
            1,
        )
        .expect("placeable breakable input");
        let hard_plan = solve_bash_feedback(&mut pool, &hard_hit).expect("container bash plan");
        assert_eq!(hard_plan.target_kind, ObjectKind::Placeable);
        assert_eq!(hard_plan.damage_applied, 0);
        assert!(hard_plan.absorbed_by_hardness);
        assert!(!hard_plan.broke_open);
        assert_eq!(hard_plan.hp_after, 20);
        assert_eq!(hard_plan.hp_ratio_after, 1.0);
        assert_eq!(hard_plan.sfx_resref, SFX_BASH_BLADE_METAL);
        assert_eq!(pool.entries().last().unwrap().text, "RESIST");
        assert_eq!(
            pool.entries().last().unwrap().kind,
            DamageNumberKind::Callout(CombatCallout::Resist)
        );

        // 3. Final killing bash on the footlocker breaks it open (`hp_after == 0`, `hp_ratio_after == 0.0`).
        let break_hit = BashAttackInput {
            raw_damage: 38,
            weapon: BashWeaponClass::HeavyBlade,
            ..hard_hit
        };
        let break_plan = solve_bash_feedback(&mut pool, &break_hit).expect("breaking bash");
        assert_eq!(break_plan.damage_applied, 23);
        assert!(break_plan.broke_open);
        assert_eq!(break_plan.hp_after, 0);
        assert_eq!(break_plan.hp_ratio_after, 0.0);
        assert_eq!(break_plan.sfx_resref, SFX_BASH_LARGE_BLADE_METAL);
        assert_eq!(pool.entries().last().unwrap().text, "23");

        // 4. Plot-invulnerable door absorbs hit and plays locked rattle SFX (`dr_metal_lock`).
        let plot_hit = BashAttackInput {
            plot_invulnerable: true,
            ..input
        };
        let plot_plan = solve_bash_feedback(&mut pool, &plot_hit).expect("plot door bash");
        assert_eq!(plot_plan.damage_applied, 0);
        assert!(plot_plan.absorbed_by_hardness);
        assert!(!plot_plan.broke_open);
        assert_eq!(plot_plan.sfx_resref, SFX_LOCKED_METAL_RATTLE);

        // 5. Min1HP door/container clamps hp_after to 1 and never breaks open even on lethal hit;
        //    also verify weapon_mat_type == 0 resolves explicitly to Unarmed.
        let min1_door = Breakable {
            min_one_hp: 1,
            hit_points: 12,
            max_hit_points: 40,
            hardness: 2,
            ..door
        };
        let unarmed = BashWeaponClass::from_base_item(Some(99), 0, false);
        assert_eq!(unarmed, BashWeaponClass::Unarmed);
        let min1_hit = bash_input_from_breakable(
            1,
            [4.0, 8.0, 0.0],
            0x2002,
            &min1_door,
            None,
            30,
            false,
            BashMaterial::Metal,
            unarmed,
            0,
        )
        .expect("min_one_hp breakable input");
        assert!(min1_hit.min_one_hp);
        let min1_plan = solve_bash_feedback(&mut pool, &min1_hit).expect("min1 bash plan");
        assert_eq!(min1_plan.damage_applied, 28);
        assert!(!min1_plan.absorbed_by_hardness);
        assert!(!min1_plan.broke_open);
        assert_eq!(min1_plan.hp_after, 1);
        assert!((min1_plan.hp_ratio_after - 1.0 / 40.0).abs() < 1e-5);
        assert_eq!(min1_plan.sfx_resref, SFX_BASH_UNARMED_METAL);
    }

    #[test]
    fn classic_and_redeemed_adapters_bridge_all_combat_outcomes_and_emit_quads() {
        let mut pool = DamageNumberPool::new();
        let pos = [0.0, 0.0, 0.0];

        // Classic melee crit -> "34!"
        let crit = AttackData { target: 10, damage: 34, result: 2, ..AttackData::default() };
        ingest_classic_attack(&mut pool, &crit, pos, false).expect("crit");
        // Classic player hit -> "-18"
        let player_hit = AttackData { target: 1, damage: 18, result: 1, ..AttackData::default() };
        ingest_classic_attack(&mut pool, &player_hit, [1.0, 0.0, 0.0], true).expect("player hit");
        // Classic ranged deflection -> "DEFLECT"
        let deflect = AttackData { target: 1, damage: 0, result: 9, ranged: 1, ..AttackData::default() };
        ingest_classic_attack(&mut pool, &deflect, [1.0, 0.0, 0.0], true).expect("deflect");
        // Classic net attack miss -> "MISS"
        let net_miss = NetAttack {
            target: ClientId(ServerId(10).client().0),
            w12: 0,
            w14: 0,
            w08: 600,
            b5c: 4,
            w64: 0,
            damage: 0,
            b40: 0,
            b48: 0,
            b3a: 1,
        };
        ingest_classic_net_attack(&mut pool, 1, &net_miss, pos, false).expect("miss");
        // Classic Force damage with Save -> "SAVED" + "28"
        ingest_classic_force_effect(&mut pool, 10, pos, 28, true, false, false).expect("force");
        // Classic heal -> "+32"
        ingest_classic_heal(&mut pool, 1, pos, 32).expect("heal");
        // Redeemed Action Combat stagger callout -> "STAGGER"
        ingest_redeemed_hit(
            &mut pool,
            &RedeemedCombatHit {
                target_id: Some(10),
                world_pos: [0.0, 0.0, 1.85],
                damage: 0,
                is_crit: false,
                is_force: false,
                is_heal: false,
                is_player_victim: false,
                callout: Some(CombatCallout::Stagger),
            },
        )
        .expect("stagger");

        let texts: Vec<&str> = pool.entries().iter().map(|e| e.text.as_str()).collect();
        assert_eq!(texts, ["34!", "-18", "DEFLECT", "MISS", "SAVED", "28", "+32", "STAGGER"]);

        // Project and build fallback 5x7 quad vertices AND textured font-atlas vertices.
        let vp = test_view_proj(Vec3::new(0.0, -8.0, 2.0), Vec3::new(0.0, 0.0, 2.0));
        let projected = pool.project_all(&vp, (1280.0, 720.0));
        assert_eq!(projected.len(), 8);

        let mut solid_buf = DamageQuadBuffers::default();
        build_damage_number_quads(&projected, None, &mut solid_buf);
        assert!(solid_buf.text.is_empty());
        assert!(solid_buf.fallback_solid.len() >= 6 * 20);
        assert_eq!(solid_buf.fallback_solid.len() % 6, 0);

        let ul = vec![[0.0, 0.25]; 128];
        let lr = vec![[0.125, 0.0]; 128];
        let font = DamageFontRef { width: 256, height: 256, ul: &ul, lr: &lr, font_height: 16.0 };
        let mut tex_buf = DamageQuadBuffers::default();
        build_damage_number_quads(&projected, Some(font), &mut tex_buf);
        assert!(tex_buf.fallback_solid.is_empty());
        // Each character emits 2 quads (drop shadow + foreground) = 12 vertices.
        let total_chars: usize = projected.iter().map(|p| p.text.len()).sum();
        assert_eq!(tex_buf.text.len(), total_chars * 12);
    }

    #[test]
    fn screen_edge_clamping_and_classic_floaty_kind_bridge() {
        let vp = test_view_proj(Vec3::new(0.0, -8.0, 2.0), Vec3::new(0.0, 0.0, 2.0));
        let viewport = (1280.0, 720.0);
        let mut pool = DamageNumberPool::new();
        // Spawn a hit near the far-right visible frustum edge; lane offset & clamping keep it readable inside margins.
        let edge_world = [8.2, 0.0, 2.0];
        pool.spawn(edge_world, DamageNumberKind::NormalDamage, 19, Some(42)).expect("edge hit");
        pool.spawn(edge_world, DamageNumberKind::NormalDamage, 21, Some(42)).expect("edge hit 2");
        let projected = pool.project_all(&vp, viewport);
        assert_eq!(projected.len(), 2);
        for p in &projected {
            assert!(
                p.screen_pos[0] >= SCREEN_EDGE_MARGIN_PX
                    && p.screen_pos[0] <= viewport.0 - SCREEN_EDGE_MARGIN_PX,
                "x out of safe margin: {}",
                p.screen_pos[0]
            );
            assert!(
                p.screen_pos[1] >= SCREEN_EDGE_MARGIN_PX
                    && p.screen_pos[1] <= viewport.1 - SCREEN_EDGE_MARGIN_PX,
                "y out of safe margin: {}",
                p.screen_pos[1]
            );
        }

        // Verify vanilla floaty::note kinds 0 (damage), 1 (heal), 2 (miss), 5 (saved), 6 (resist).
        pool.clear();
        ingest_classic_floaty_kind(&mut pool, 7, [0.0, 0.0, 2.0], 0, -15, false);
        ingest_classic_floaty_kind(&mut pool, 7, [0.0, 0.0, 2.0], 0, -9, true);
        ingest_classic_floaty_kind(&mut pool, 7, [0.0, 0.0, 2.0], 0, 0, false);
        ingest_classic_floaty_kind(&mut pool, 7, [0.0, 0.0, 2.0], 1, 24, false);
        ingest_classic_floaty_kind(&mut pool, 7, [0.0, 0.0, 2.0], 2, 0, false);
        ingest_classic_floaty_kind(&mut pool, 7, [0.0, 0.0, 2.0], 5, 0, false);
        ingest_classic_floaty_kind(&mut pool, 7, [0.0, 0.0, 2.0], 6, 0, false);
        let texts: Vec<&str> = pool.entries().iter().map(|e| e.text.as_str()).collect();
        assert_eq!(texts, ["15", "-9", "RESIST", "+24", "MISS", "SAVED", "RESIST"]);
    }

    #[test]
    fn all_bash_sfx_resrefs_exist_in_retail_chitin_key_when_installed() {
        let Some(dir) = crate::discover_install() else { return };
        let Ok(res) = crate::resources::Resources::new(&dir, None, crate::resources::DEFAULT_TEXTURE_PACK) else { return };
        let wav_type = tsl_formats::ResType::from_extension("wav").expect("wav restype");
        let all_resrefs = [
            SFX_BASH_LIGHTSABER_METAL,
            SFX_BASH_LIGHTSABER_METAL_ALT,
            SFX_BASH_LIGHTSABER_WOOD,
            SFX_BASH_BLADE_METAL,
            SFX_BASH_LARGE_BLADE_METAL,
            SFX_BASH_UNARMED_METAL,
            SFX_BASH_BLASTER_METAL,
            SFX_BASH_BLADE_WOOD,
            SFX_BASH_UNARMED_WOOD,
            SFX_BASH_BLADE_STONE,
            SFX_BASH_UNARMED_STONE,
            SFX_LOCKED_METAL_RATTLE,
            SFX_LOCKED_WOOD_RATTLE,
            SFX_LOCKED_STONE_RATTLE,
        ];
        for resref in all_resrefs {
            assert!(
                resref.len() <= 16 && resref.is_ascii(),
                "invalid ResRef length/encoding: {resref}"
            );
            assert!(
                res.resman.locate(resref, wav_type).is_some(),
                "bash SFX ResRef '{resref}.wav' missing from retail chitin.key"
            );
        }
    }
}
