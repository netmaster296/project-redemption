//! Force Sight Echo Galaxy Map overlay & OG 2004 Bink32-style Malachor V cinematic takeover.
//!
//! - [`EchoMapOverlay`] renders a living **Force-Fire & Echo Wake** Force Sight visualization over
//!   `3D_PlanetDisplay` whenever the Exile possesses **Force Sight** (`spells.2da` row `176 / 0xb0`):
//!   each major Echo origin (Malachor V, Peragus II, Korriban, Dxun) burns inside a flickering
//!   Force-fire that sheds expanding shockwave ripples across space (zero inter-planet lines);
//!   whenever a ripple's wake sweeps across a downstream planet, that world visibly flares and
//!   pulses with resonant Force energy.
//! - [`MalachorEchoTakeover`] plays full-window 2.35:1 widescreen Cycles HIP Part 1 (`22.0 s`,
//!   528 frames + `malachor_pt1.wav`) and Part 2 (`15.0 s`, 360 frames + `malachor_pt2.wav`)
//!   cinematics via [`crate::movie::Gfx`] with synchronized 48 kHz stereo audio and **ZERO stamped
//!   captions** over rendered footage, with a clean procedural fallback when frames are absent.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use tsl_audio::mixer::Mixer;
use tsl_audio::system::VoiceId;
use tsl_render::overlay::Takeover;
use tsl_sim::disturbances::{
    EchoPolarity, GalaxyEchoState, MAL_STATE_DOMINION_DARK, MAL_STATE_MERCY_LIGHT,
    MAL_STATE_UNDIVIDED_WITNESS, PLANET_MALACHOR_V,
};

use crate::movie::Gfx;

/// A planet button's normalized anchor inside `3D_PlanetDisplay` (`0.0..=1.0`).
#[derive(Clone, Debug, PartialEq)]
pub struct EchoNode {
    pub planet: i32,
    pub u: f32,
    pub v: f32,
    pub intensity: f32,
    pub polarity: EchoPolarity,
    pub interactive: bool,
    pub flashpoint: bool,
    pub interference_sources: u8,
}

/// Clickable top-left Force Sight toggle pill rectangle inside `3D_PlanetDisplay` (`x, y, w, h`).
pub const FORCE_SIGHT_PILL_ON: (i32, i32, i32, i32) = (6, 5, 258, 26);
pub const FORCE_SIGHT_PILL_OFF: (i32, i32, i32, i32) = (6, 5, 168, 16);

/// Live Force Sight Echo overlay state attached to `3D_PlanetDisplay` in [`crate::gui_scene::LiveViews`].
#[derive(Clone, Debug)]
pub struct EchoMapOverlay {
    /// Control address of `3D_PlanetDisplay` in `MemWorld`.
    pub label: u32,
    /// Toggle switch: `true` renders full Force Sight Echo fires/ripples; `false` shows pure vanilla
    /// 3D starfield with only a subtle clickable `[F] FORCE SIGHT: OFF` toggle pill.
    pub active: bool,
    pub state: GalaxyEchoState,
    pub selected_planet: i32,
    pub nodes: Vec<EchoNode>,
}

impl EchoMapOverlay {
    fn node_pos(&self, planet: i32, wf: f32, hf: f32) -> Option<(f32, f32)> {
        self.nodes
            .iter()
            .find(|n| n.planet == planet)
            .map(|n| (n.u * wf, n.v * hf))
    }

    /// Composites the animated **Force-Fire & Ripple-Wake** Echo visualization directly onto
    /// `3D_PlanetDisplay`'s RGBA frame (`width * height * 4` bytes, top row first) at `time` (seconds).
    /// Zero lines between events: fires engulf each Echo origin, shockwave ripples expand outward,
    /// and every planet swept by a ripple's wake pulses brightly with resonant energy.
    pub fn composite(&self, rgba: &mut [u8], width: u32, height: u32, time: f32) {
        let (w, h) = (width as usize, height as usize);
        if w == 0 || h == 0 || rgba.len() < w * h * 4 {
            return;
        }
        let wf = w as f32;
        let hf = h as f32;
        let max_r = wf.hypot(hf) * 0.72;

        // When toggled OFF by the player, keep the vanilla 3D galaxy map 100% pristine and render
        // only a compact clickable top-left toggle pill so the player can re-enable Force Sight anytime.
        if !self.active {
            let (px, py, pw, ph) = FORCE_SIGHT_PILL_OFF;
            let (pxu, pyu) = (px.max(0) as usize, py.max(0) as usize);
            let box_w = (pw as usize).min(w.saturating_sub(10));
            fill_rect_blend(rgba, w, h, pxu, pyu, box_w, ph as usize, [10, 16, 28], 0.72);
            draw_rect_border(rgba, w, h, pxu, pyu, box_w, ph as usize, [0.36, 0.70, 0.92], 0.60);
            draw_text_5x7(rgba, w, h, pxu + 6, pyu + 5, "[F] FORCE SIGHT: OFF", [168, 212, 240]);
            return;
        }

        // Collect all active Echo Origins (Malachor V + every completed main-story world!).
        // EVERY completed world generates live expanding echoes; the currently selected origin
        // projects full galaxy-spanning shockwaves while other completed worlds radiate clean,
        // compact harmonic ripples so all story echoes remain simultaneously alive and legible!
        let selected_is_origin = self.state.origins.iter().any(|o| o.planet == self.selected_planet);
        struct WaveSource {
            planet: i32,
            x: f32,
            y: f32,
            polarity: EchoPolarity,
            rgb: [f32; 3],
            is_primary: bool,
            emits_ripples: bool,
            magnitude: f32,
            ring_count: usize,
            radii: [f32; 3],
            alphas: [f32; 3],
            max_span: f32,
        }
        let mut sources: Vec<WaveSource> = Vec::with_capacity(self.state.origins.len());
        for (idx, orig) in self.state.origins.iter().enumerate() {
            let Some((ox, oy)) = self.node_pos(orig.planet, wf, hf) else {
                continue;
            };
            let is_primary = orig.planet == PLANET_MALACHOR_V;
            let is_focused = orig.planet == self.selected_planet || (!selected_is_origin && is_primary);
            let emits_ripples = true;
            let ring_count = if is_focused {
                if is_primary { 3 } else { 2 }
            } else {
                2
            };
            let span = if is_focused {
                if is_primary {
                    max_r * 1.12
                } else {
                    max_r * (0.58 + (orig.magnitude / 18.0).clamp(0.0, 0.36))
                }
            } else if is_primary {
                max_r * 0.50
            } else {
                max_r * (0.26 + (orig.magnitude / 28.0).clamp(0.0, 0.14))
            };
            let speed = if is_primary { 0.14_f32 } else { 0.16_f32 + (idx as f32 * 0.017) % 0.07 };
            let base_gain = if is_focused {
                if is_primary { 0.56_f32 } else { (orig.magnitude / 18.0).clamp(0.36, 0.52) }
            } else if is_primary {
                0.30_f32
            } else {
                (orig.magnitude / 26.0).clamp(0.20, 0.30)
            };
            let mut radii = [0.0_f32; 3];
            let mut alphas = [0.0_f32; 3];
            for k in 0..ring_count {
                let phase = (time * speed + idx as f32 * 0.27 + k as f32 / ring_count as f32).fract();
                radii[k] = 18.0 + phase * span;
                let env = (phase * 5.0).min(1.0) * (1.0 - phase).powf(1.05);
                alphas[k] = env * base_gain;
            }
            sources.push(WaveSource {
                planet: orig.planet,
                x: ox,
                y: oy,
                polarity: orig.polarity,
                rgb: polarity_rgb(orig.polarity),
                is_primary,
                emits_ripples,
                magnitude: orig.magnitude,
                ring_count,
                radii,
                alphas,
                max_span: span + 28.0,
            });
        }

        let origin_rgb = polarity_rgb(self.state.malachor_polarity);

        // 1. Subtle Force Sight twilight wash + expanding shockwave ripples (sharp leading crest,
        //    trailing luminous wake behind each wave, brightening on constructive interference).
        for py in 0..h {
            let yf = py as f32 + 0.5;
            let vy = (yf / hf - 0.5) * 2.0;
            for px in 0..w {
                let xf = px as f32 + 0.5;
                let vx = (xf / wf - 0.5) * 2.0;
                let idx = (py * w + px) * 4;

                let vig = (1.0 - (vx * vx * 0.22 + vy * vy * 0.28)).clamp(0.55, 1.0);
                let mut r = rgba[idx] as f32 * (0.76 * vig) + 8.0 * vig;
                let mut g = rgba[idx + 1] as f32 * (0.72 * vig) + 5.0 * vig;
                let mut b = rgba[idx + 2] as f32 * (0.92 * vig) + 18.0 * vig;

                let mut wr = 0.0_f32;
                let mut wg = 0.0_f32;
                let mut wb = 0.0_f32;
                let mut hit_sources = 0u32;
                let mut sum_amp = 0.0_f32;

                for src in &sources {
                    if !src.emits_ripples {
                        continue;
                    }
                    let dx = xf - src.x;
                    let dy = yf - src.y;
                    let dist = dx.hypot(dy);
                    if dist > src.max_span {
                        continue;
                    }
                    let mut amp = 0.0_f32;
                    for k in 0..src.ring_count {
                        let lag = src.radii[k] - dist;
                        // Asymmetric ripple: crisp bright forward crest (-5..+2 px) + soft trailing wake (0..22 px).
                        if lag > -5.5 && lag < 22.0 {
                            let crest = if lag <= 0.0 {
                                (-lag * lag / 3.2).exp()
                            } else {
                                (-lag * lag / 5.5).exp() * 0.85 + (-lag / 9.5).exp() * 0.34
                            };
                            amp += crest * src.alphas[k];
                        }
                    }
                    if amp > 0.010 {
                        // Gentle angular flame-ripple shimmer along the expanding shockwave crest.
                        let ang = dy.atan2(dx);
                        let shimmer = 0.90 + 0.14 * (ang * 9.0 - time * 3.4 + dist * 0.04).sin();
                        let a = amp * shimmer;
                        hit_sources += 1;
                        sum_amp += a;
                        wr += src.rgb[0] * a;
                        wg += src.rgb[1] * a;
                        wb += src.rgb[2] * a;
                    }
                }

                if sum_amp > 0.004 {
                    let boost: f32 = if hit_sources >= 2 { 1.70 } else { 1.0 };
                    let scale = (195.0_f32 * boost).min(245.0);
                    r += (wr * scale).min(220.0);
                    g += (wg * scale).min(220.0);
                    b += (wb * scale).min(238.0);
                }

                rgba[idx] = r.clamp(0.0, 255.0) as u8;
                rgba[idx + 1] = g.clamp(0.0, 255.0) as u8;
                rgba[idx + 2] = b.clamp(0.0, 255.0) as u8;
                rgba[idx + 3] = 255;
            }
        }

        // 2. Living Force-Fire engulfing each discovered Echo Origin event (compact unclipped scale, ZERO lines!).
        for (idx, src) in sources.iter().enumerate() {
            let fire_radius = if src.is_primary {
                34.0
            } else {
                20.0 + (src.magnitude / 18.0).clamp(0.0, 4.0)
            };
            draw_event_fire(
                rgba,
                w,
                h,
                src.x,
                src.y,
                fire_radius,
                src.polarity,
                time,
                idx as f32 * 1.73,
                src.is_primary,
            );
        }

        // 3. Wake-Triggered Planetary Energy Pulses: as each event's ripple sweeps across a planet,
        //    that planet surges and rings with Force energy in its wake!
        for node in &self.nodes {
            let cx = node.u * wf;
            let cy = node.v * hf;
            let base_col = polarity_rgb(node.polarity);
            let is_origin = sources.iter().any(|s| s.planet == node.planet);

            // Compute exact wake excitation from every ripple currently sweeping over this world.
            let mut wake_energy = 0.0_f32;
            let mut wake_r = 0.0_f32;
            let mut wake_g = 0.0_f32;
            let mut wake_b = 0.0_f32;
            let mut best_wake = 0.0_f32;
            let mut best_lag = 0.0_f32;
            let mut wave_hits = 0u32;

            for src in &sources {
                if !src.emits_ripples || src.planet == node.planet {
                    continue;
                }
                let dist = (cx - src.x).hypot(cy - src.y);
                for k in 0..src.ring_count {
                    let lag = src.radii[k] - dist;
                    if lag >= -14.0 && lag <= 115.0 {
                        let impact = if lag < 0.0 {
                            (-lag * lag / 34.0).exp()
                        } else {
                            (-lag / 42.0).exp() * (0.74 + 0.26 * (lag * 0.22).cos())
                        };
                        let intensity_gain = (0.58 + 0.52 * (node.intensity / 7.5)).clamp(0.45, 1.35);
                        let e = impact * (src.alphas[k] * 3.1).min(1.15) * intensity_gain;
                        if e > 0.03 {
                            wave_hits += 1;
                            wake_energy += e;
                            wake_r += src.rgb[0] * e;
                            wake_g += src.rgb[1] * e;
                            wake_b += src.rgb[2] * e;
                            if e > best_wake {
                                best_wake = e;
                                best_lag = lag.max(0.0);
                            }
                        }
                    }
                }
            }

            let wake_clamped = wake_energy.clamp(0.0, 1.50);
            let wake_col = if wake_energy > 0.001 {
                let inv = 1.0 / wake_energy;
                [
                    (wake_r * inv * 0.72 + base_col[0] * 0.28).clamp(0.0, 1.0),
                    (wake_g * inv * 0.72 + base_col[1] * 0.28).clamp(0.0, 1.0),
                    (wake_b * inv * 0.72 + base_col[2] * 0.28).clamp(0.0, 1.0),
                ]
            } else {
                base_col
            };

            // Quiet ambient aura on non-origin planets, surging dramatically when struck by a ripple's wake!
            let ambient_pulse = 0.85 + 0.15 * (time * 2.8 + node.planet as f32 * 0.9).sin();
            if !is_origin {
                let base_r = if node.flashpoint { 15.0 } else { 10.0 };
                let base_str = if node.flashpoint { 0.44 } else { 0.26 };
                draw_radial_halo(rgba, w, h, cx, cy, base_r * ambient_pulse, base_col, base_str);
            }

            if wake_clamped > 0.04 {
                // Incandescent wake-surge corona expanding boldly past the planet icon!
                let surge_r = 21.0 + wake_clamped * 16.0 + if node.flashpoint { 5.0 } else { 0.0 };
                let surge_str = (0.48 + wake_clamped * 0.52).min(1.0);
                draw_radial_halo(rgba, w, h, cx, cy, surge_r, wake_col, surge_str);

                // Hot incandescent inner flash right around the planet rim as the ripple hits!
                let hot_col = [
                    (wake_col[0] * 0.48 + 0.52).min(1.0),
                    (wake_col[1] * 0.48 + 0.52).min(1.0),
                    (wake_col[2] * 0.48 + 0.52).min(1.0),
                ];
                draw_radial_halo(rgba, w, h, cx, cy, 15.5 + wake_clamped * 6.5, hot_col, (wake_clamped * 0.70).min(0.95));

                // Secondary resonant shock-ring radiating off the struck planet like a rung bell!
                let ring_r = 14.5 + (best_lag * 0.22).min(18.0);
                let ring_a = (0.35 + wake_clamped * 0.65).min(0.98);
                draw_thin_ring(rgba, w, h, cx, cy, ring_r, 1.85, hot_col, ring_a);

                // Crisp 4-point Force energy flare piercing outward past the planet silhouette!
                if wake_clamped > 0.15 || wave_hits >= 2 {
                    let flare_len = 20.0 + wake_clamped * 14.0;
                    draw_star_flare(rgba, w, h, cx, cy, flare_len, hot_col, (0.35 + wake_clamped * 0.65).min(0.98));
                }
            } else if node.flashpoint && !is_origin {
                // Simmering unresolved Flashpoint ring awaiting the next passing Echo ripple.
                draw_thin_ring(rgba, w, h, cx, cy, 14.0 + 1.8 * ambient_pulse, 1.3, base_col, 0.56);
            }

            // Crisp targeting lock ring around the currently selected planet
            if node.planet == self.selected_planet {
                draw_thin_ring(rgba, w, h, cx, cy, 20.5, 1.7, [0.96, 0.98, 1.0], 0.90);
            }
        }

        // 4. Clean clickable Force Sight toggle pill in top-left dark corner (zero G0-T0 clutter).
        let active_origins = self.state.origins.len();
        let status_line = match self.state.malachor_state {
            MAL_STATE_MERCY_LIGHT => format!("ECHOES: {active_origins} | MALACHOR HARMONIZED"),
            MAL_STATE_DOMINION_DARK => format!("ECHOES: {active_origins} | WOUND DEEPENED"),
            MAL_STATE_UNDIVIDED_WITNESS => format!("ECHOES: {active_origins} | MALACHOR WITNESSED"),
            _ if self.state.origins.iter().any(|o| o.planet == PLANET_MALACHOR_V) => {
                format!("ECHOES: {active_origins} | RIFT-ZERO BURNING")
            }
            _ => format!("ECHOES: {active_origins} | STORY WAKE ACTIVE"),
        };
        let (px, py, pw, ph) = FORCE_SIGHT_PILL_ON;
        let (pxu, pyu) = (px.max(0) as usize, py.max(0) as usize);
        let box_w = (pw as usize).min(w.saturating_sub(10));
        fill_rect_blend(rgba, w, h, pxu, pyu, box_w, ph as usize, [12, 8, 24], 0.72);
        draw_rect_border(rgba, w, h, pxu, pyu, box_w, ph as usize, origin_rgb, 0.62);
        draw_text_5x7(rgba, w, h, pxu + 5, pyu + 4, "[F] FORCE SIGHT: ON", [222, 192, 255]);
        draw_text_5x7(rgba, w, h, pxu + 5, pyu + 14, &status_line, [242, 230, 255]);
    }
}

pub fn polarity_rgb(polarity: EchoPolarity) -> [f32; 3] {
    match polarity {
        EchoPolarity::DissonantVoid => [0.76, 0.28, 1.00],    // Electric Violet-Magenta
        EchoPolarity::DarkNexus => [1.00, 0.24, 0.18],        // Flaring Crimson
        EchoPolarity::HarmonizedLight => [0.45, 0.84, 1.00],  // Luminous Silver-Blue
        EchoPolarity::CorruptedDark => [0.95, 0.14, 0.24],    // Deep Crimson-Obsidian
        EchoPolarity::UndividedAmethyst => [0.80, 0.44, 1.00], // Sovereign Amethyst
    }
}

fn add_pixel(rgba: &mut [u8], w: usize, h: usize, x: i32, y: i32, rgb: [f32; 3], alpha: f32) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 || alpha <= 0.001 {
        return;
    }
    let idx = (y as usize * w + x as usize) * 4;
    let a = alpha.clamp(0.0, 1.0) * 255.0;
    rgba[idx] = (rgba[idx] as f32 + rgb[0] * a).min(255.0) as u8;
    rgba[idx + 1] = (rgba[idx + 1] as f32 + rgb[1] * a).min(255.0) as u8;
    rgba[idx + 2] = (rgba[idx + 2] as f32 + rgb[2] * a).min(255.0) as u8;
    rgba[idx + 3] = 255;
}

fn draw_radial_halo(rgba: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, radius: f32, rgb: [f32; 3], strength: f32) {
    let r_i = radius.ceil() as i32;
    let x0 = (cx.floor() as i32 - r_i).max(0);
    let x1 = (cx.ceil() as i32 + r_i).min(w as i32 - 1);
    let y0 = (cy.floor() as i32 - r_i).max(0);
    let y1 = (cy.ceil() as i32 + r_i).min(h as i32 - 1);
    let inv_r2 = 1.0 / (radius * radius).max(1.0);
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let d2 = dx * dx + dy * dy;
            if d2 <= radius * radius {
                let t = 1.0 - (d2 * inv_r2).sqrt();
                let a = t * t * strength;
                add_pixel(rgba, w, h, x, y, rgb, a);
            }
        }
    }
}

fn draw_thin_ring(rgba: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, radius: f32, thickness: f32, rgb: [f32; 3], alpha: f32) {
    let pad = (radius + thickness + 2.0).ceil() as i32;
    let x0 = (cx.floor() as i32 - pad).max(0);
    let x1 = (cx.ceil() as i32 + pad).min(w as i32 - 1);
    let y0 = (cy.floor() as i32 - pad).max(0);
    let y1 = (cy.ceil() as i32 + pad).min(h as i32 - 1);
    let inv_s = 1.0 / (thickness * thickness).max(0.25);
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let delta = (dx.hypot(dy) - radius).abs();
            if delta < thickness * 2.4 {
                let a = (-delta * delta * inv_s).exp() * alpha;
                add_pixel(rgba, w, h, x, y, rgb, a);
            }
        }
    }
}

fn draw_segment(rgba: &mut [u8], w: usize, h: usize, p0: (f32, f32), p1: (f32, f32), rgb: [f32; 3], alpha: f32) {
    let steps = (p1.0 - p0.0).hypot(p1.1 - p0.1).ceil().max(1.0) as i32;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = p0.0 + (p1.0 - p0.0) * t;
        let y = p0.1 + (p1.1 - p0.1) * t;
        add_pixel(rgba, w, h, x.round() as i32, y.round() as i32, rgb, alpha);
    }
}

/// Renders a living, flickering Force-Fire engulfing an Echo Origin event (`(cx, cy)`),
/// with upward-licking animated flame tongues, incandescent heart, polarity-tinted mid-flames,
/// and rising ember sparks.
#[allow(clippy::too_many_arguments)]
fn draw_event_fire(
    rgba: &mut [u8],
    w: usize,
    h: usize,
    cx: f32,
    cy: f32,
    radius: f32,
    polarity: EchoPolarity,
    time: f32,
    seed: f32,
    is_primary: bool,
) {
    let (core_col, mid_col, tip_col): ([f32; 3], [f32; 3], [f32; 3]) = match polarity {
        EchoPolarity::DissonantVoid => (
            [1.00, 0.94, 0.86], // Incandescent pale-gold white core
            [1.00, 0.44, 0.16], // Roaring molten amber-flame body
            [0.78, 0.18, 0.96], // Ethereal Force-wound violet tips
        ),
        EchoPolarity::DarkNexus | EchoPolarity::CorruptedDark => (
            [1.00, 0.92, 0.66], // White-gold blaze heart
            [1.00, 0.34, 0.08], // Molten orange-crimson fire
            [0.82, 0.06, 0.14], // Deep blood-ember tips
        ),
        EchoPolarity::HarmonizedLight => (
            [0.96, 0.99, 1.00], // Blistering star-white core
            [0.42, 0.86, 1.00], // Luminous silver-azure Force flame
            [0.18, 0.48, 0.96], // Cool sapphire wisp tips
        ),
        EchoPolarity::UndividedAmethyst => (
            [1.00, 0.95, 0.84], // Warm white-gold heart
            [0.88, 0.50, 1.00], // Sovereign amethyst flame
            [0.54, 0.18, 0.88], // Deep astral violet tips
        ),
    };

    let pad_x = (radius * 1.65).ceil() as i32;
    let pad_top = (radius * 1.95).ceil() as i32;
    let pad_bot = (radius * 1.25).ceil() as i32;
    let x0 = (cx.floor() as i32 - pad_x).max(0);
    let x1 = (cx.ceil() as i32 + pad_x).min(w as i32 - 1);
    let y0 = (cy.floor() as i32 - pad_top).max(0);
    let y1 = (cy.ceil() as i32 + pad_bot).min(h as i32 - 1);
    let gain = if is_primary { 1.24_f32 } else { 1.00_f32 };

    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        // Smooth vertical & horizontal viewport edge margin taper so flame tongues NEVER hard-clip!
        let top_fade = (y as f32 / 14.0).clamp(0.0, 1.0);
        let bot_fade = ((h as f32 - 1.0 - y as f32) / 10.0).clamp(0.0, 1.0);
        let v_fade = top_fade * bot_fade;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            // Balanced upward flame buoyancy (screen -Y is up): compact flickering tongues without hitting neighbors!
            let up_stretch = if dy < 0.0 { 0.80 } else { 1.22 };
            let r_eff = dx.hypot(dy * up_stretch);
            if r_eff > radius * 1.45 {
                continue;
            }
            let ang = dy.atan2(dx);
            // Multi-octave organic flickering flame tongues licking radially + upward off the world.
            let t1 = (ang * 5.0 - time * 4.4 + seed + r_eff * 0.11).sin();
            let t2 = (ang * 9.0 + time * 6.2 - seed * 1.7 - r_eff * 0.16).sin();
            let t3 = (ang * 3.0 - time * 2.7 + seed * 0.6).cos();
            let crown_bias = if dy < 0.0 { (-dy / (r_eff + 1.0)) * 0.24 } else { 0.0 };
            let tongue = 0.78 + 0.20 * t1 + 0.11 * t2 + 0.08 * t3 + crown_bias;
            let norm = r_eff / (radius * tongue).max(4.0);
            if norm >= 1.0 {
                continue;
            }
            let heat = (1.0 - norm).powf(1.22);
            // Turbulence flicker inside the flame body so it reads like live fire rather than a flat disc.
            let flicker = 0.84 + 0.16 * (r_eff * 0.32 - time * 7.5 + ang * 4.0 + seed).sin();
            let h_fade = (x as f32 / 10.0).clamp(0.0, 1.0) * ((w as f32 - 1.0 - x as f32) / 10.0).clamp(0.0, 1.0);
            let alpha = (heat * flicker * gain * v_fade * h_fade).clamp(0.0, 0.96);

            let rgb = if heat > 0.62 {
                let u = ((heat - 0.62) / 0.38).clamp(0.0, 1.0);
                [
                    mid_col[0] + (core_col[0] - mid_col[0]) * u,
                    mid_col[1] + (core_col[1] - mid_col[1]) * u,
                    mid_col[2] + (core_col[2] - mid_col[2]) * u,
                ]
            } else {
                let u = (heat / 0.62).clamp(0.0, 1.0);
                [
                    tip_col[0] + (mid_col[0] - tip_col[0]) * u,
                    tip_col[1] + (mid_col[1] - tip_col[1]) * u,
                    tip_col[2] + (mid_col[2] - tip_col[2]) * u,
                ]
            };
            add_pixel(rgba, w, h, x, y, rgb, alpha);
        }
    }

    // Rising embers / sparks peeling off the burning event crown.
    let ember_count = if is_primary { 16 } else { 8 };
    for i in 0..ember_count {
        let fi = i as f32;
        let life = (time * 0.55 + fi * 0.17 + seed * 0.31).fract();
        let ang = -std::f32::consts::FRAC_PI_2 + (fi * 2.39996 + seed).sin() * 1.55;
        let dist = radius * (0.48 + life * 0.92);
        let sway = (time * 5.0 + fi * 1.7).sin() * 4.0 * life;
        let ex = cx + ang.cos() * dist + sway;
        let ey = cy + ang.sin() * dist - life * 9.0;
        let ea = (1.0 - life).powf(1.1) * (life * 6.0).min(1.0) * 0.96;
        let ix = ex.round() as i32;
        let iy = ey.round() as i32;
        add_pixel(rgba, w, h, ix, iy, core_col, ea);
        add_pixel(rgba, w, h, ix + 1, iy, mid_col, ea * 0.65);
        add_pixel(rgba, w, h, ix - 1, iy, mid_col, ea * 0.45);
        add_pixel(rgba, w, h, ix, iy - 1, mid_col, ea * 0.65);
    }
}

/// Crisp 4-point resonant energy star flare drawn when a Force Echo ripple's wake hits a planet.
fn draw_star_flare(rgba: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, length: f32, rgb: [f32; 3], strength: f32) {
    let steps = length.ceil().max(4.0) as i32;
    for dir in [(1.0_f32, 0.0_f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        for s in 1..=steps {
            let frac = s as f32 / steps as f32;
            let a = (1.0 - frac).powf(1.6) * strength;
            let px = (cx + dir.0 * s as f32).round() as i32;
            let py = (cy + dir.1 * s as f32).round() as i32;
            add_pixel(rgba, w, h, px, py, rgb, a);
            add_pixel(rgba, w, h, px + dir.1.abs() as i32, py + dir.0.abs() as i32, rgb, a * 0.45);
            add_pixel(rgba, w, h, px - dir.1.abs() as i32, py - dir.0.abs() as i32, rgb, a * 0.45);
        }
    }
}

fn fill_rect_blend(rgba: &mut [u8], w: usize, h: usize, x0: usize, y0: usize, rw: usize, rh: usize, rgb: [u8; 3], alpha: f32) {
    let x1 = (x0 + rw).min(w);
    let y1 = (y0 + rh).min(h);
    let inv = 1.0 - alpha;
    for y in y0..y1 {
        for x in x0..x1 {
            let idx = (y * w + x) * 4;
            rgba[idx] = (rgba[idx] as f32 * inv + rgb[0] as f32 * alpha) as u8;
            rgba[idx + 1] = (rgba[idx + 1] as f32 * inv + rgb[1] as f32 * alpha) as u8;
            rgba[idx + 2] = (rgba[idx + 2] as f32 * inv + rgb[2] as f32 * alpha) as u8;
            rgba[idx + 3] = 255;
        }
    }
}

fn draw_rect_border(rgba: &mut [u8], w: usize, h: usize, x0: usize, y0: usize, rw: usize, rh: usize, rgb: [f32; 3], alpha: f32) {
    if rw < 2 || rh < 2 {
        return;
    }
    let (x1, y1) = ((x0 + rw - 1) as i32, (y0 + rh - 1) as i32);
    for x in x0 as i32..=x1 {
        add_pixel(rgba, w, h, x, y0 as i32, rgb, alpha);
        add_pixel(rgba, w, h, x, y1, rgb, alpha);
    }
    for y in y0 as i32..=y1 {
        add_pixel(rgba, w, h, x0 as i32, y, rgb, alpha);
        add_pixel(rgba, w, h, x1, y, rgb, alpha);
    }
}

/// Compact 5x7 uppercase bitmap font for the minimal Echo Map status badge.
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0E],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x01, 0x0E],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        _ => [0x00; 7],
    }
}

pub fn draw_text_5x7(rgba: &mut [u8], w: usize, h: usize, x0: usize, y0: usize, text: &str, rgb: [u8; 3]) {
    let mut cx = x0;
    for ch in text.chars() {
        let g = glyph_5x7(ch);
        for (ry, &bits) in g.iter().enumerate() {
            let py = y0 + ry;
            if py >= h {
                continue;
            }
            for rx in 0..5 {
                if (bits >> (4 - rx)) & 1 != 0 {
                    let px = cx + rx;
                    if px < w {
                        let idx = (py * w + px) * 4;
                        rgba[idx] = rgb[0];
                        rgba[idx + 1] = rgb[1];
                        rgba[idx + 2] = rgb[2];
                        rgba[idx + 3] = 255;
                    }
                }
            }
        }
        cx += 6;
    }
}

// ====================================================================================================
// OG 2004 Bink32-Style Malachor V Cinematic Takeover (`Part1` & `Part2` + Synced Stereo Audio!)
// ====================================================================================================

const FALLBACK_W: u32 = 640;
const FALLBACK_H: u32 = 272;
const DEFAULT_CINEMA_FPS: f64 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MalachorPart {
    /// Part 1 (72.000 s, 2160 frames @ 30 fps in v27; auto-detects shorter legacy renders):
    /// Inexpugnable Command Ship Slaughter -> Multi-Class Fleet Duel -> Ravager Kills -> Flagship Push-In.
    Part1,
    /// Part 2 (24.000 s, 720 frames @ 30 fps in v22; auto-detects shorter legacy renders):
    /// Bao-Dur Surface Relay -> Mass Shadow Generator -> Vacuum Silence -> Shattering ->
    /// 1:1 Vanilla Ravager -> Trayus Core -> Exile Severing From the Force.
    Part2,
}

impl MalachorPart {
    pub fn duration_secs(self) -> f64 {
        match self {
            MalachorPart::Part1 => 72.0,
            MalachorPart::Part2 => 19.0,
        }
    }

    pub fn total_frames(self) -> usize {
        self.frames_at_fps(DEFAULT_CINEMA_FPS)
    }

    pub fn frames_at_fps(self, fps: f64) -> usize {
        (self.duration_secs() * fps).round() as usize
    }

    pub fn frames_subdir(self) -> &'static str {
        match self {
            MalachorPart::Part1 => "frames_pt1",
            MalachorPart::Part2 => "frames_pt2",
        }
    }

    pub fn wav_filename(self) -> &'static str {
        match self {
            MalachorPart::Part1 => "malachor_pt1.wav",
            MalachorPart::Part2 => "malachor_pt2.wav",
        }
    }
}

/// Base loudness calibration for Malachor V Force Echo cinematics (`malachor_pt1.wav` /
/// `malachor_pt2.wav` are mastered at -13.5 LUFS, ~8 dB louder than KOTOR II's -21.6 LUFS
/// `bridge_malachor_loop.wav` and `prioritygroups.2da` `STREAMS_MUSIC = 64/127`).
/// Combined with the player's `Movie Volume` and `Music Volume` sliders (`0.0..=1.0`), this puts
/// playback right in the comfortable -20..-22 LUFS range matching KOTOR II gameplay.
pub const MALACHOR_CINEMA_BASE_GAIN: f32 = 0.50;

/// Computes linear stereo gain for `MalachorEchoTakeover` honoring the player's movie, music,
/// and master volume settings (`0.0..=1.0` each).
pub fn malachor_cinema_gain(movie: f32, music: f32, master: f32) -> f32 {
    let mv = movie.clamp(0.0, 1.0);
    let mu = music.clamp(0.0, 1.0);
    let ma = master.clamp(0.0, 1.0);
    (mv * mu * ma * MALACHOR_CINEMA_BASE_GAIN).clamp(0.0, 0.72)
}

struct CinemaAudio {
    mixer: Arc<Mutex<Mixer>>,
    _output: tsl_audio::output::Output,
    voice: VoiceId,
    paused_ms: u32,
}

impl CinemaAudio {
    fn open_pcm(pcm: Arc<tsl_audio::decode::Pcm>, label: &str, gain: f32) -> Option<CinemaAudio> {
        if std::env::var_os("TSL_AUDIO_NULL").is_some_and(|v| v == "1") {
            return None;
        }
        let g = gain.clamp(0.0, 1.0);
        let rate = pcm.rate;
        let mixer = Arc::new(Mutex::new(Mixer::new(48000)));
        let output = tsl_audio::output::open(mixer.clone()).ok()?;
        let voice = mixer.lock().unwrap_or_else(|e| e.into_inner()).start(pcm, rate, false, (g, g));
        println!("malachor cinema: synced audio {label} ({rate} Hz, gain {g:.2})");
        Some(CinemaAudio { mixer, _output: output, voice, paused_ms: 0 })
    }

    fn open(wav_path: &std::path::Path, gain: f32) -> Option<CinemaAudio> {
        if std::env::var_os("TSL_AUDIO_NULL").is_some_and(|v| v == "1") {
            return None;
        }
        let bytes = std::fs::read(wav_path).ok()?;
        let pcm = Arc::new(tsl_audio::decode::decode(&bytes).ok()?);
        Self::open_pcm(pcm, &wav_path.display().to_string(), gain)
    }

    fn pause(&mut self) {
        self.paused_ms = self.mixer.lock().unwrap_or_else(|e| e.into_inner()).pause(self.voice);
    }

    fn resume(&mut self) {
        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).resume(self.voice, self.paused_ms);
    }

    fn stop(&mut self) {
        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).stop(self.voice);
    }
}

const CINEMA_PREFETCH_WINDOW: usize = 48;

struct PrefetchState {
    /// Current playback frame index; workers keep `[cursor .. cursor + CINEMA_PREFETCH_WINDOW]` decoded!
    cursor: usize,
    total_frames: usize,
    ready: BTreeMap<usize, Vec<u8>>,
    in_flight: HashSet<usize>,
    failed: HashSet<usize>,
    stop: bool,
}

/// Multi-threaded background PNG frame decoder & bounded ring/sliding-window buffer for
/// zero-stall, zero-hitch full-window cinematic playback (`MalachorEchoTakeover`).
struct FramePrefetcher {
    dir: PathBuf,
    frame_size: (u32, u32),
    shared: Arc<(Mutex<PrefetchState>, Condvar)>,
    workers: Vec<std::thread::JoinHandle<()>>,
}

impl FramePrefetcher {
    fn spawn(dir: PathBuf, frame_size: (u32, u32), total_frames: usize) -> Self {
        let shared = Arc::new((
            Mutex::new(PrefetchState {
                cursor: 0,
                total_frames,
                ready: BTreeMap::new(),
                in_flight: HashSet::new(),
                failed: HashSet::new(),
                stop: false,
            }),
            Condvar::new(),
        ));
        let worker_count = std::thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(4, 8))
            .unwrap_or(4)
            .min(total_frames.max(1));
        let mut workers = Vec::with_capacity(worker_count);
        for wid in 0..worker_count {
            let shared = Arc::clone(&shared);
            let dir = dir.clone();
            if let Ok(handle) = std::thread::Builder::new()
                .name(format!("malachor-cinema-dec-{wid}"))
                .spawn(move || {
                    let (lock, cvar) = &*shared;
                    loop {
                        let next_idx = {
                            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
                            loop {
                                if st.stop {
                                    return;
                                }
                                let end = (st.cursor + CINEMA_PREFETCH_WINDOW).min(st.total_frames);
                                let pick = (st.cursor..end).find(|i| {
                                    !st.ready.contains_key(i)
                                        && !st.in_flight.contains(i)
                                        && !st.failed.contains(i)
                                });
                                if let Some(idx) = pick {
                                    st.in_flight.insert(idx);
                                    break idx;
                                }
                                st = cvar.wait(st).unwrap_or_else(|e| e.into_inner());
                            }
                        };
                        let path = dir.join(format!("frame_{:04}.png", next_idx + 1));
                        let decoded = load_png_rgba(&path)
                            .filter(|(w, h, _)| (*w, *h) == frame_size)
                            .map(|(_, _, px)| px);
                        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
                        st.in_flight.remove(&next_idx);
                        if !st.stop && next_idx >= st.cursor && next_idx < st.cursor + CINEMA_PREFETCH_WINDOW + 4 {
                            if let Some(px) = decoded {
                                st.ready.insert(next_idx, px);
                            } else {
                                st.failed.insert(next_idx);
                            }
                        }
                        cvar.notify_all();
                    }
                })
            {
                workers.push(handle);
            }
        }
        FramePrefetcher { dir, frame_size, shared, workers }
    }

    fn take_frame(&self, frame_idx: usize) -> Option<Vec<u8>> {
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        if frame_idx > st.cursor {
            st.cursor = frame_idx;
            st.ready.retain(|&k, _| k >= frame_idx);
            st.failed.retain(|&k| k >= frame_idx);
            cvar.notify_all();
        } else if frame_idx < st.cursor {
            st.cursor = frame_idx;
            cvar.notify_all();
        }
        if let Some(px) = st.ready.remove(&frame_idx) {
            cvar.notify_all();
            return Some(px);
        }
        // If a background worker is already decoding this exact frame, wait briefly for it
        // instead of duplicating PNG decode work on the main thread!
        while st.in_flight.contains(&frame_idx) && !st.stop {
            st = cvar.wait(st).unwrap_or_else(|e| e.into_inner());
            if let Some(px) = st.ready.remove(&frame_idx) {
                cvar.notify_all();
                return Some(px);
            }
            if st.failed.contains(&frame_idx) {
                return None;
            }
        }
        drop(st);
        // Fallback immediate decode only if playback jumped beyond the prefetched window.
        let path = self.dir.join(format!("frame_{:04}.png", frame_idx + 1));
        load_png_rgba(&path)
            .filter(|(w, h, _)| (*w, *h) == self.frame_size)
            .map(|(_, _, px)| px)
    }

    /// Waits briefly for the initial `min_ready` frames to finish background PNG decoding before
    /// starting the playback clock & audio stream so frame 0 launches at full 30 fps with zero hitch.
    fn wait_initial(&self, min_ready: usize, max_wait: std::time::Duration) {
        let (lock, cvar) = &*self.shared;
        let deadline = Instant::now() + max_wait;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        let want = min_ready.min(st.total_frames);
        while !st.stop && st.ready.len() + st.failed.len() < want {
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            let (next, res) = cvar.wait_timeout(st, rem).unwrap_or_else(|e| e.into_inner());
            st = next;
            if res.timed_out() {
                break;
            }
        }
    }

    fn shutdown(&mut self) {
        {
            let (lock, cvar) = &*self.shared;
            if let Ok(mut st) = lock.lock() {
                st.stop = true;
                st.ready.clear();
            }
            cvar.notify_all();
        }
        for handle in self.workers.drain(..) {
            let _ = handle.join();
        }
    }
}

impl Drop for FramePrefetcher {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Full-window 2.35:1 widescreen Bink32-style Malachor V cinematic takeover (`Part1` or `Part2`).
///
/// Plays Cycles HIP-rendered frames (`1280x544`) with **ZERO stamped captions**, a multi-threaded
/// background PNG prefetch ring buffer, and synchronized 48 kHz stereo audio (`malachor_pt1.wav` /
/// `malachor_pt2.wav`) pre-decoded asynchronously so frame 0 launches instantaneously with zero
/// stall or hitching. Skippable anytime via Esc/Space/Click.
pub struct MalachorEchoTakeover {
    part: MalachorPart,
    start: Instant,
    paused_at: Option<Instant>,
    paused_total: f64,
    cancelled: bool,
    frames_dir: Option<PathBuf>,
    prefetcher: Option<FramePrefetcher>,
    fps: f64,
    total_frames: usize,
    wav_path: Option<PathBuf>,
    audio_gain: f32,
    audio_preload: Option<std::thread::JoinHandle<Option<Arc<tsl_audio::decode::Pcm>>>>,
    audio_started: bool,
    audio: Option<CinemaAudio>,
    gfx: Option<Gfx>,
    frame_size: (u32, u32),
    last_frame_idx: usize,
    uploaded_frame_idx: usize,
    rgba: Vec<u8>,
}

impl MalachorEchoTakeover {
    pub fn new(part: MalachorPart) -> MalachorEchoTakeover {
        Self::new_with_gain(part, malachor_cinema_gain(0.85, 0.85, 1.0))
    }

    pub fn new_with_gain(part: MalachorPart, audio_gain: f32) -> MalachorEchoTakeover {
        let frames_dir = discover_part_frames_dir(part);
        let (fps, total_frames) = detect_part_cadence(part, frames_dir.as_deref());
        let frame_size = frames_dir
            .as_deref()
            .and_then(|d| probe_png_dimensions(&d.join("frame_0001.png")))
            .unwrap_or((FALLBACK_W, FALLBACK_H));
        let wav_path = discover_malachor_wav(part);
        if let Some(dir) = frames_dir.as_deref() {
            println!(
                "malachor cinema: {:?} frames {} ({total_frames} frames @ {fps:.0} fps = {:.1} s, {}x{})",
                part,
                dir.display(),
                total_frames as f64 / fps.max(1.0),
                frame_size.0,
                frame_size.1,
            );
        } else {
            println!(
                "malachor cinema: {:?} using procedural fallback ({total_frames} frames @ {fps:.0} fps)",
                part
            );
        }
        // Start background PNG prefetch pool immediately at frame 0 so frame 0 is already decoded
        // before the first `draw()` call!
        let prefetcher = frames_dir
            .as_ref()
            .map(|dir| FramePrefetcher::spawn(dir.clone(), frame_size, total_frames));
        // Pre-read & decode the stereo WAV asynchronously on a background thread so audio launch
        // on `step()` is instantaneous!
        let audio_preload = if std::env::var_os("TSL_AUDIO_NULL").is_some_and(|v| v == "1") {
            None
        } else {
            wav_path.clone().and_then(|path| {
                std::thread::Builder::new()
                    .name("malachor-cinema-wav".into())
                    .spawn(move || {
                        let bytes = std::fs::read(&path).ok()?;
                        tsl_audio::decode::decode(&bytes).ok().map(Arc::new)
                    })
                    .ok()
            })
        };
        let rgba = vec![0u8; (frame_size.0 * frame_size.1 * 4) as usize];
        MalachorEchoTakeover {
            part,
            start: Instant::now(),
            paused_at: None,
            paused_total: 0.0,
            cancelled: false,
            frames_dir,
            prefetcher,
            fps,
            total_frames,
            wav_path,
            audio_gain: audio_gain.clamp(0.0, 1.0),
            audio_preload,
            audio_started: false,
            audio: None,
            gfx: None,
            frame_size,
            last_frame_idx: usize::MAX,
            uploaded_frame_idx: usize::MAX,
            rgba,
        }
    }

    /// Actual playback duration (seconds) based on the detected frame count and cadence.
    pub fn duration_secs(&self) -> f64 {
        (self.total_frames as f64) / self.fps.max(1.0)
    }

    fn elapsed(&self) -> f64 {
        let now = self.paused_at.unwrap_or_else(Instant::now);
        (now.saturating_duration_since(self.start).as_secs_f64() - self.paused_total).max(0.0)
    }

    fn update_frame(&mut self, frame_idx: usize) {
        if frame_idx == self.last_frame_idx {
            return;
        }
        self.last_frame_idx = frame_idx;
        let loaded = if let Some(ref pre) = self.prefetcher {
            pre.take_frame(frame_idx)
        } else {
            self.frames_dir
                .as_deref()
                .and_then(|dir| load_png_rgba(&dir.join(format!("frame_{:04}.png", frame_idx + 1))))
                .filter(|(w, h, _)| (*w, *h) == self.frame_size)
                .map(|(_, _, px)| px)
        };
        if let Some(pixels) = loaded {
            self.rgba = pixels;
        } else {
            render_procedural_malachor_frame(
                &mut self.rgba,
                self.frame_size.0,
                self.frame_size.1,
                frame_idx,
                self.part,
            );
        }
    }
}

impl Takeover for MalachorEchoTakeover {
    fn step(&mut self) -> bool {
        if !self.audio_started && !self.cancelled {
            self.audio_started = true;
            // Warm the first 6 frames in background (typically <40 ms on 4-8 cores) before
            // starting audio and frame-0 timer so playback starts silky smooth without catch-up drops.
            if let Some(ref pre) = self.prefetcher {
                pre.wait_initial(6, std::time::Duration::from_millis(250));
            }
            // Start cinematic audio strictly AFTER Viewer has flushed Sound::flush_takeover_calls,
            // guaranteeing 0 ms of background music bleed before frame 0!
            let preloaded_pcm = self.audio_preload.take().and_then(|h| h.join().ok()).flatten();
            self.audio = match (preloaded_pcm, self.wav_path.as_deref()) {
                (Some(pcm), Some(path)) => CinemaAudio::open_pcm(pcm, &path.display().to_string(), self.audio_gain),
                (Some(pcm), None) => CinemaAudio::open_pcm(pcm, "preloaded", self.audio_gain),
                (None, Some(path)) => CinemaAudio::open(path, self.audio_gain),
                (None, None) => None,
            };
            self.start = Instant::now();
            self.paused_total = 0.0;
        }
        let dur = (self.total_frames as f64) / self.fps.max(1.0);
        !self.cancelled && self.elapsed() < dur
    }

    fn cancel(&mut self, why: &'static str) {
        if let Some(a) = self.audio.as_mut() {
            a.stop();
        }
        self.audio = None;
        if let Some(pre) = self.prefetcher.as_mut() {
            pre.shutdown();
        }
        println!("malachor echo {:?}: skipped ({why})", self.part);
        self.cancelled = true;
    }

    fn input_event(&mut self, event: u32) {
        if tsl_render::overlay::CANCEL_EVENTS.contains(&event) {
            self.cancel("key");
        }
    }

    fn cancel_all(&mut self, why: &'static str) {
        self.cancel(why);
    }

    fn focus(&mut self, gained: bool) {
        if !gained && self.paused_at.is_none() {
            self.paused_at = Some(Instant::now());
            if let Some(a) = self.audio.as_mut() {
                a.pause();
            }
        } else if gained
            && let Some(p) = self.paused_at.take()
        {
            self.paused_total += p.elapsed().as_secs_f64();
            if let Some(a) = self.audio.as_mut() {
                a.resume();
            }
        }
    }

    fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        size: (u32, u32),
    ) {
        let max_idx = self.total_frames.saturating_sub(1);
        let frame_idx = ((self.elapsed() * self.fps).floor() as usize).min(max_idx);
        self.update_frame(frame_idx);
        let fresh_gfx = self.gfx.is_none();
        let gfx = self
            .gfx
            .get_or_insert_with(|| Gfx::new(device.clone(), queue.clone(), format, self.frame_size));
        // Only upload the 2.78 MB RGBA frame to the GPU when the 30 fps movie frame actually
        // advances (prevents multi-GB/s PCIe upload storms & PNG decoder starvation on high-refresh
        // / unlocked Mailbox swapchains!).
        if fresh_gfx || self.uploaded_frame_idx != frame_idx {
            gfx.upload(&self.rgba);
            self.uploaded_frame_idx = frame_idx;
        }
        gfx.draw(target, size);
    }

    fn finish(mut self: Box<Self>) -> f64 {
        if let Some(a) = self.audio.as_mut() {
            a.stop();
        }
        self.audio = None;
        if let Some(pre) = self.prefetcher.as_mut() {
            pre.shutdown();
        }
        self.elapsed()
    }
}

fn scan_max_frame_number(dir: &std::path::Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut max_n = 0usize;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else { continue };
        if let Some(stem) = s.strip_prefix("frame_").and_then(|r| r.strip_suffix(".png"))
            && let Ok(n) = stem.parse::<usize>()
        {
            max_n = max_n.max(n);
        }
    }
    max_n
}

fn detect_part_cadence(part: MalachorPart, frames_dir: Option<&std::path::Path>) -> (f64, usize) {
    if let Some(dir) = frames_dir {
        let max_n = scan_max_frame_number(dir);
        if max_n > 0 {
            // Legacy v2..v4 renders ran at 24 fps (528 frames for Part 1 / 360 frames for Part 2).
            // All v5..v20 renders run at 30 fps (e.g. 1200 frames = 40.0 s Part 1, 540 frames = 18.0 s Part 2).
            let legacy_24 = matches!((part, max_n), (MalachorPart::Part1, 528) | (MalachorPart::Part2, 360));
            let fps = if legacy_24 { 24.0 } else { 30.0 };
            return (fps, max_n);
        }
    }
    (DEFAULT_CINEMA_FPS, part.frames_at_fps(DEFAULT_CINEMA_FPS))
}

fn discover_part_frames_dir(part: MalachorPart) -> Option<PathBuf> {
    for media in tsl_render::resources::malachor_media_dirs() {
        let sub = media.join(part.frames_subdir());
        if sub.join("frame_0001.png").is_file() {
            return Some(sub);
        }
        if part == MalachorPart::Part1 && media.join("frame_0001.png").is_file() {
            return Some(media);
        }
    }
    None
}

fn discover_malachor_wav(part: MalachorPart) -> Option<PathBuf> {
    tsl_render::resources::find_malachor_media_file(part.wav_filename())
}

/// Discovers the seamless Mark Griskey-style somber KOTOR II bridge loop (`bridge_malachor_loop.wav`).
pub fn discover_bridge_loop_wav() -> Option<PathBuf> {
    tsl_render::resources::find_malachor_media_file("bridge_malachor_loop.wav")
}

fn probe_png_dimensions(path: &std::path::Path) -> Option<(u32, u32)> {
    let f = std::fs::File::open(path).ok()?;
    let dec = png::Decoder::new(std::io::BufReader::new(f));
    let reader = dec.read_info().ok()?;
    let info = reader.info();
    Some((info.width, info.height))
}

fn load_png_rgba(path: &std::path::Path) -> Option<(u32, u32, Vec<u8>)> {
    let f = std::fs::File::open(path).ok()?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(f));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    Some((info.width, info.height, buf))
}

/// Self-contained procedural 2.35:1 fallback frame (zero text stamps) when external rendered frames are absent.
pub fn render_procedural_malachor_frame(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    frame_idx: usize,
    part: MalachorPart,
) {
    let (w, h) = (width as usize, height as usize);
    let total = part.total_frames().max(1) as f32;
    let t = (frame_idx as f32 / total).clamp(0.0, 1.0);
    let collapse = match part {
        MalachorPart::Part1 => 0.0,
        MalachorPart::Part2 => ((t - 0.13) / 0.65).clamp(0.0, 1.0),
    };

    for px in rgba.chunks_exact_mut(4) {
        px[0] = 4;
        px[1] = 4;
        px[2] = 12;
        px[3] = 255;
    }
    for i in 0..220u32 {
        let sx = ((i.wrapping_mul(7919) ^ 0x5a3c) % width) as usize;
        let sy = ((i.wrapping_mul(4217) ^ 0x19e5) % (height * 2 / 3)) as usize;
        let br = 120 + ((i * 37) % 130) as u8;
        let idx = (sy * w + sx) * 4;
        rgba[idx] = br;
        rgba[idx + 1] = br;
        rgba[idx + 2] = br.saturating_add(15);
    }

    let pcx = w as f32 * 0.5;
    let pcy = h as f32 * 1.48;
    let pr = h as f32 * 0.96;
    for y in (h / 3)..h {
        let dy = y as f32 - pcy;
        for x in 0..w {
            let dx = x as f32 - pcx;
            let d = dx.hypot(dy);
            if d <= pr {
                let rim = ((d / pr - 0.88) / 0.12).clamp(0.0, 1.0);
                let crack_wave = ((dx * 0.045 + dy * 0.03).sin() * (dx * 0.03 - dy * 0.05).cos()).abs();
                let crack = if collapse > 0.05 && crack_wave < 0.06 { collapse } else { 0.0 };
                let r = (18.0 * (1.0 - collapse) + 18.0 * collapse + rim * 70.0 + crack * 210.0).min(255.0) as u8;
                let g = (76.0 * (1.0 - collapse) + 12.0 * collapse + rim * 85.0 + crack * 75.0).min(255.0) as u8;
                let b = (62.0 * (1.0 - collapse) + 28.0 * collapse + rim * 160.0 + crack * 245.0).min(255.0) as u8;
                let idx = (y * w + x) * 4;
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
            }
        }
    }

    for k in 0..6 {
        let shift = t * 48.0;
        let plunge = collapse * collapse * 90.0;
        let rx = (w as f32 * 0.18 + k as f32 * 22.0 + shift * 0.35).min(w as f32 - 16.0);
        let ry = h as f32 * 0.34 + (k as f32 - 2.5) * 14.0 + plunge;
        draw_radial_halo(rgba, w, h, rx, ry, 7.0, [0.22, 0.78, 1.0], 0.85);
        let mx = (w as f32 * 0.82 - k as f32 * 20.0 - shift * 0.45).max(16.0);
        let my = h as f32 * 0.30 + (k as f32 - 2.5) * 16.0 + plunge;
        draw_radial_halo(rgba, w, h, mx, my, 9.0, [1.0, 0.36, 0.08], 0.90);
        if part == MalachorPart::Part1 {
            let bx = rx + ((frame_idx as f32 * 9.0 + k as f32 * 53.0) % (mx - rx).max(12.0));
            draw_segment(rgba, w, h, (bx, ry), (bx + 14.0, my * 0.3 + ry * 0.7), [0.28, 1.0, 0.48], 0.85);
        }
    }

    if collapse > 0.0 {
        let shock_r = 18.0 + collapse * (w as f32 * 0.62);
        draw_thin_ring(rgba, w, h, pcx, h as f32 * 0.56, shock_r, 3.5, [0.76, 0.32, 1.0], 0.88);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_sim::disturbances::{EchoOrigin, PLANET_DXUN, PLANET_KORRIBAN, PLANET_PERAGUS, PLANET_TELOS};

    #[test]
    fn echo_map_overlay_composites_multi_origin_flashpoints_cleanly() {
        let state = GalaxyEchoState {
            origin_planet: PLANET_MALACHOR_V,
            origin_year_bby: 3960,
            origin_magnitude: 10.0,
            malachor_state: 0,
            malachor_polarity: EchoPolarity::DissonantVoid,
            peragus_state: 0,
            disturbances_resolved: 0,
            completed_worlds: 3,
            origins: vec![
                EchoOrigin { planet: PLANET_MALACHOR_V, label: "Malachor V", year_tag: "3960 BBY", magnitude: 10.0, polarity: EchoPolarity::DissonantVoid },
                EchoOrigin { planet: PLANET_KORRIBAN, label: "Korriban", year_tag: "Sith Nexus", magnitude: 7.6, polarity: EchoPolarity::DarkNexus },
                EchoOrigin { planet: PLANET_PERAGUS, label: "Peragus II", year_tag: "3951 BBY", magnitude: 6.8, polarity: EchoPolarity::DissonantVoid },
                EchoOrigin { planet: PLANET_DXUN, label: "Dxun", year_tag: "War Scar", magnitude: 6.4, polarity: EchoPolarity::DarkNexus },
            ],
            planets: vec![],
        };
        let overlay = EchoMapOverlay {
            label: 0x1000,
            active: true,
            state,
            selected_planet: PLANET_MALACHOR_V,
            nodes: vec![
                EchoNode { planet: PLANET_MALACHOR_V, u: 0.27, v: 0.27, intensity: 7.35, polarity: EchoPolarity::DissonantVoid, interactive: true, flashpoint: true, interference_sources: 4 },
                EchoNode { planet: PLANET_KORRIBAN, u: 0.85, v: 0.31, intensity: 7.81, polarity: EchoPolarity::DarkNexus, interactive: false, flashpoint: true, interference_sources: 3 },
                EchoNode { planet: PLANET_PERAGUS, u: 0.18, v: 0.77, intensity: 5.64, polarity: EchoPolarity::DissonantVoid, interactive: false, flashpoint: true, interference_sources: 2 },
                EchoNode { planet: PLANET_TELOS, u: 0.35, v: 0.69, intensity: 5.23, polarity: EchoPolarity::DissonantVoid, interactive: false, flashpoint: false, interference_sources: 2 },
            ],
        };
        let (w, h) = (532u32, 214u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        overlay.composite(&mut rgba, w, h, 1.25);

        let sample = |u: f32, v: f32| {
            let x = (u * w as f32) as usize;
            let y = (v * h as f32) as usize;
            let idx = (y * w as usize + x) * 4;
            (rgba[idx], rgba[idx + 1], rgba[idx + 2])
        };
        let mal = sample(0.27, 0.27);
        let kor = sample(0.85, 0.31);
        assert!(mal.2 > 130 && mal.0 > 95, "Malachor V epicenter must glow electric violet: {mal:?}");
        assert!(kor.0 > 110, "Korriban Dark Nexus Flashpoint must flare crimson: {kor:?}");

        let mut rgba_later = vec![0u8; (w * h * 4) as usize];
        overlay.composite(&mut rgba_later, w, h, 2.75);
        assert_ne!(rgba, rgba_later, "Multi-origin Force Echo waves must animate across time");

        // When toggled OFF, the starfield center stays completely untouched (zero Force tint/fires)
        // while only the compact top-left `[F] FORCE SIGHT: OFF` pill is drawn.
        let mut off_overlay = overlay.clone();
        off_overlay.active = false;
        let mut rgba_off = vec![0u8; (w * h * 4) as usize];
        off_overlay.composite(&mut rgba_off, w, h, 1.25);
        let mid_idx = ((h as usize / 2) * w as usize + (w as usize / 2)) * 4;
        assert_eq!(&rgba_off[mid_idx..mid_idx + 3], &[0, 0, 0], "Force Sight OFF must leave starfield untouched");
        let pill_idx = (10 * w as usize + 18) * 4;
        assert!(rgba_off[pill_idx + 2] > 10, "Force Sight OFF must still render subtle clickable toggle pill");
    }

    #[test]
    fn procedural_malachor_cinematic_renders_part1_and_part2() {
        let mut pt1 = vec![0u8; (FALLBACK_W * FALLBACK_H * 4) as usize];
        let mut pt2 = vec![0u8; (FALLBACK_W * FALLBACK_H * 4) as usize];
        render_procedural_malachor_frame(&mut pt1, FALLBACK_W, FALLBACK_H, 12, MalachorPart::Part1);
        render_procedural_malachor_frame(&mut pt2, FALLBACK_W, FALLBACK_H, 300, MalachorPart::Part2);
        assert_ne!(pt1, pt2, "Part 2 collapse must visually diverge from Part 1 orbital battle");
    }

    #[test]
    fn detects_v20_cutscene_cadence_and_durations() {
        assert_eq!(MalachorPart::Part1.duration_secs(), 72.0);
        assert_eq!(MalachorPart::Part2.duration_secs(), 19.0);
        assert_eq!(detect_part_cadence(MalachorPart::Part1, None), (30.0, 2160));
        assert_eq!(detect_part_cadence(MalachorPart::Part2, None), (30.0, 570));
        if let Some(d1) = discover_part_frames_dir(MalachorPart::Part1) {
            let (fps, frames) = detect_part_cadence(MalachorPart::Part1, Some(&d1));
            assert!(fps >= 24.0 && frames >= 528, "unexpected Part1 cadence: ({fps}, {frames}) in {}", d1.display());
        }
        if let Some(d2) = discover_part_frames_dir(MalachorPart::Part2) {
            let (fps, frames) = detect_part_cadence(MalachorPart::Part2, Some(&d2));
            assert!(fps >= 24.0 && frames >= 360, "unexpected Part2 cadence: ({fps}, {frames}) in {}", d2.display());
        }
    }

    #[test]
    fn frame_prefetcher_decodes_frames_in_background_and_handles_seeks() {
        let dir = std::env::temp_dir().join(format!(
            "pr_echo_prefetch_test_{}_{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (w, h) = (8u32, 4u32);
        let total = 12usize;
        for i in 0..total {
            let path = dir.join(format!("frame_{:04}.png", i + 1));
            let f = std::fs::File::create(&path).unwrap();
            let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            let mut data = vec![0u8; (w * h * 4) as usize];
            for px in data.chunks_exact_mut(4) {
                px[0] = (i as u8).wrapping_mul(17);
                px[1] = 200u8.wrapping_sub(i as u8 * 11);
                px[2] = 64;
                px[3] = 255;
            }
            writer.write_image_data(&data).unwrap();
        }
        let mut pre = FramePrefetcher::spawn(dir.clone(), (w, h), total);
        for i in [0usize, 1, 2, 3, 8, 9, 11] {
            let px = pre.take_frame(i).expect("decoded frame");
            assert_eq!(px.len(), (w * h * 4) as usize);
            assert_eq!(px[0], (i as u8).wrapping_mul(17));
            assert_eq!(px[1], 200u8.wrapping_sub(i as u8 * 11));
            assert_eq!(px[3], 255);
        }
        pre.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn malachor_cinema_gain_scales_with_movie_music_and_master_volumes() {
        // Default 85/85/100 stays safely below clipping (~0.36..0.44 instead of loud 0.92).
        let def = malachor_cinema_gain(0.85, 0.85, 1.0);
        assert!(def > 0.25 && def < 0.50, "default cinema gain should sit in -20..-22 LUFS band, got {def}");
        assert_eq!(malachor_cinema_gain(0.0, 0.85, 1.0), 0.0, "muted movie slider must mute cinema");
        assert_eq!(malachor_cinema_gain(0.85, 0.85, 0.0), 0.0, "muted master slider must mute cinema");
        assert!(
            malachor_cinema_gain(0.85, 0.0, 1.0) < def,
            "lowering music slider must lower Malachor score gain"
        );
    }
}
