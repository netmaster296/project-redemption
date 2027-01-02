//! - `new_object`: the hider made by the ported constructor (CSWGuiInGameMap's constructor makes it), with
//! the game's initialized data the port reads written into
//! the GUI's memory, which holds no image data
//! - `panel_added`: OnPanelAdded's SetExtent of it (0, 0, ftol(ratio x 588), ftol(ratio x 294)) and
//! InitializeMapNotes' draw flag
//! - `draw_object`: the screen's virtual method after the panel (a viewport over LBL_Map's extent) and the
//! ported Draw in it; the MemWorld's draws are the screen's overlay.
//!
//! The mouse and the note stepping are below.

use tsl_gui::mem::{Draw, MemWorld};
use tsl_gui::world::{Mem, Res, World};
use tsl_render::gui_maphider::{self as port, Frame, ListNote, Waypoint};
use tsl_render::minimap::AreaMap;

pub use tsl_render::gui_maphider::{quad, scaled};
/// The sizes of the note buttons (the current one and the others).
pub use tsl_render::gui_maphider::{CURRENT_NOTE, NOTE};

const REFERENCE: (f64, f64) = (800.0, 600.0);

fn ftol(x: f64) -> i32 {
    tsl_gui::fpu::ftol(x)
}

fn f32_of(x: f64) -> f32 {
    x as f32
}

/// The width and height ratios (the manager's size over 800 x 600, each stored as a float).
pub fn ratios(manager: (i32, i32)) -> (f32, f32) {
    (f32_of(manager.0 as f64 / REFERENCE.0), f32_of(manager.1 as f64 / REFERENCE.1))
}

/// The control's size (CSWGuiInGameMap::OnPanelAdded sets it to ftol(ratio x 588) by ftol(ratio x 294)).
pub fn extent(ratio: (f32, f32)) -> (i32, i32) {
    (ftol(ratio.0 as f64 * 588.0), ftol(ratio.1 as f64 * 294.0))
}

/// CSWGuiControl's SetExtent (the hider's dispatch table slot 1; called directly: the viewer's GUI memory has no
/// copy of the hider's dispatch table).
const F_CONTROL_SET_EXTENT: u32 = 0x0041_4b70;

/// The hider made in the GUI's memory (CSWGuiInGameMap's constructor: `CSWGuiMapHider::CSWGuiMapHider` on
/// its +0x...; here a block of its own), the game's static data the port reads written first.
pub fn new_object(w: &mut MemWorld<crate::gui::ResHost>) -> Res<u32> {
    w.w32(port::REFERENCE_WIDTH, 800)?;
    w.w32(port::REFERENCE_HEIGHT, 600)?;
    w.w32(port::MAP_FLAG, 1)?;
    w.w32(port::COVER_FLAG, 1)?;
    let at = w.alloc(port::SIZE)?;
    port::construct(w, at)?;
    w.reset_scratch();
    Ok(at)
}

/// OnPanelAdded for the hider: its extent from the manager's ratios, and InitializeMapNotes'
/// (whether the module has its map picture: Draw draws nothing without one).
pub fn panel_added(w: &mut MemWorld<crate::gui::ResHost>, object: u32, has_picture: bool) -> Res<()> {
    let m = w.manager;
    let size = (w.r16(m + tsl_gui::obj::manager::WIDTH)? as i16 as i32, w.r16(m + tsl_gui::obj::manager::HEIGHT)? as i16 as i32);
    let (ew, eh) = extent(ratios(size));
    let at = w.scratch(16)?;
    for (i, v) in [0, 0, ew, eh].iter().enumerate() {
        w.wi32(at + 4 * i as u32, *v)?;
    }
    w.tcall(F_CONTROL_SET_EXTENT, object, &[at])?;
    w.w32(object + port::hider::ON, u32::from(has_picture))?;
    w.reset_scratch();
    Ok(())
}

/// CSWGuiImage's constructor, its dispatch table slots SetExtent (+4) and Draw, and its parameters' SetImage and
/// SetDrawStyle.
const F_IMAGE_CTOR: u32 = 0x0041_6290;
const F_IMAGE_SET_IMAGE: u32 = 0x0041_6090;
const F_IMAGE_SET_DRAW_STYLE: u32 = 0x0041_61e0;
const V_IMAGE_SET_EXTENT: u32 = 0x04;
const V_IMAGE_DRAW: u32 = 0x0c;
/// A CSWGuiImage's size and its parameters' place in it.
const IMAGE_SIZE: u32 = 0x54;
const IMAGE_PARAMS: u32 = 0x28;

/// The screen's picture: a CSWGuiImage made by its
/// constructor in the GUI's memory (here a block of its own).
pub fn new_image(w: &mut MemWorld<crate::gui::ResHost>) -> Res<u32> {
    let at = w.alloc(IMAGE_SIZE)?;
    w.tcall(F_IMAGE_CTOR, at, &[])?;
    w.reset_scratch();
    Ok(at)
}

/// OnPanelAdded for the picture: its SetExtent with (0, 0, ftol(ratio x 588), ftol(ratio x 294)) (before
/// the hider's), then SetImage(&resref, 0) and SetDrawStyle(0) on its parameters (ingamemap_lifted::picture's resref).
pub fn set_picture(w: &mut MemWorld<crate::gui::ResHost>, image: u32, resref: &[u8; 16]) -> Res<()> {
    let end = resref.iter().position(|&b| b == 0).unwrap_or(resref.len());
    if let Ok(name) = std::str::from_utf8(&resref[..end]) {
        if name.eq_ignore_ascii_case(M074_MAP_TEXTURE) {
            ensure_m074_minimap_texture(w);
        } else if let Some(area) = name.to_ascii_lowercase().strip_prefix("lbl_map") {
            ensure_207tel_minimap_overlay(w, area);
        }
    }
    let m = w.manager;
    let size = (w.r16(m + tsl_gui::obj::manager::WIDTH)? as i16 as i32, w.r16(m + tsl_gui::obj::manager::HEIGHT)? as i16 as i32);
    let (ew, eh) = extent(ratios(size));
    let at = w.scratch(16)?;
    for (i, v) in [0, 0, ew, eh].iter().enumerate() {
        w.wi32(at + 4 * i as u32, *v)?;
    }
    w.vcall(image, V_IMAGE_SET_EXTENT, &[at])?;
    let r = w.scratch(16)?;
    w.write(r, resref)?;
    w.tcall(F_IMAGE_SET_IMAGE, image + IMAGE_PARAMS, &[r, 0])?;
    w.tcall(F_IMAGE_SET_DRAW_STYLE, image + IMAGE_PARAMS, &[0])?;
    w.reset_scratch();
    Ok(())
}

/// In-memory procedural KOTOR II map texture registered for Citadel Station Module 074
/// Outer Trade Concourse & Vehicle Yard (`X in [198..242]`, `Y in [-158..-112]`).
pub const M074_MAP_TEXTURE: &str = "lbl_map_m074";

/// Returns `true` when `module` is a Citadel Station host module (`201tel` or `202tel`) and world
/// `(x, y)` lies inside Module 074 Outer Trade Concourse & Vehicle Yard (`X in [198..242]`,
/// `Y in [-158..-112]`). Suppressed in Classic Vanilla mode.
pub fn is_in_module_074_area(module: &str, x: f32, y: f32) -> bool {
    if tsl_sim::server::is_classic_vanilla_only() {
        return false;
    }
    let m = module.trim();
    if !m.eq_ignore_ascii_case("201tel") && !m.eq_ignore_ascii_case("202tel") {
        return false;
    }
    (198.0..=242.0).contains(&x) && (-158.0..=-112.0).contains(&y)
}

/// Returns `true` when the active party leader in `r` is standing inside Citadel Station Module 074.
pub fn runner_in_module_074(r: &tsl_sim::script::Runner) -> bool {
    let server = &r.server;
    let entry = server.module.entry_area.trim();
    let area_name = if entry.is_empty() { server.module.name.as_str() } else { entry };
    let Some(&leader_id) = server.party.creatures.first() else {
        return false;
    };
    let Some(c) = server.area.as_ref().and_then(|a| a.creature(tsl_world::ObjectId(leader_id))) else {
        return false;
    };
    let p = c.data.object.position();
    is_in_module_074_area(area_name, p[0], p[1])
}

/// Exact isotropic `MapFields` (`NorthAxis = 0`, `1:1` world scale centered in `588x294`) covering
/// Module 074 Outer Trade Concourse & 5-Pad Vehicle Apron (`X in [196..244]`, `Y in [-158..-110]`,
/// extending cleanly across `X in [172..268]` across the full 2:1 frame).
pub fn m074_map_fields() -> tsl_render::minimap::MapFields {
    tsl_render::minimap::MapFields {
        res_x: 16,
        north_axis: 0,
        world: [196.0, -110.0, 244.0, -158.0],
        map: [147, 0, 441, 294],
        zoom: 1,
    }
}

fn seg_dist(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let len2 = vx * vx + vy * vy;
    if len2 <= 1e-6 {
        return (px - ax).hypot(py - ay);
    }
    let t = (((px - ax) * vx + (py - ay) * vy) / len2).clamp(0.0, 1.0);
    (px - (ax + t * vx)).hypot(py - (ay + t * vy))
}

/// Evaluates a crisp top-down spacecraft hull silhouette SDF in pad-local coordinates
/// (`lx`, `ly` in meters around the pad center, `+ly` pointing North toward the orbital launch bay).
fn m074_ship_sdf(pad_idx: usize, lx: f32, ly: f32) -> f32 {
    match pad_idx {
        // Pad 1: Czerka TS-40 Utility Shuttle (sturdy boxy fuselage + twin wide aft sponsons)
        0 => {
            let hull = box_sdf(lx, ly - 0.15, 0.92, 1.95);
            let nose = box_sdf(lx, ly - 2.15, 0.62, 0.45);
            let pods = box_sdf(lx.abs() - 1.35, ly + 0.85, 0.48, 1.05);
            hull.min(nose).min(pods)
        }
        // Pad 2: Exchange Viper-K Skiff (sleek swept-forward needle + twin side nacelles)
        1 => {
            let spine = box_sdf(lx, ly + 0.05, 0.50, 2.35);
            let canopy = box_sdf(lx, ly - 0.45, 0.78, 0.85);
            let prong_l = seg_dist(lx.abs(), ly, 0.45, -0.75, 1.48, 1.55) - 0.28;
            let aft = box_sdf(lx.abs() - 0.95, ly + 1.55, 0.34, 0.62);
            spine.min(canopy).min(prong_l).min(aft)
        }
        // Pad 3: Corellian CX-9 Interceptor (hero sharp delta-wing needle interceptor)
        2 => {
            let fuselage = box_sdf(lx, ly + 0.10, 0.46, 2.55);
            let wing = seg_dist(lx.abs(), ly, 0.38, 1.25, 1.72, -1.35) - 0.34;
            let tail = box_sdf(lx, ly + 1.25, 1.55, 0.48);
            let thrusters = box_sdf(lx.abs() - 0.72, ly + 2.05, 0.28, 0.42);
            fuselage.min(wing).min(tail).min(thrusters)
        }
        // Pad 4: TSF Aegis-IV Patrol Cutter (armored patrol wedge + twin gun pods)
        3 => {
            let wedge_w = (1.42 - (ly + 1.8) * 0.24).clamp(0.45, 1.42);
            let hull = box_sdf(lx, ly, wedge_w, 2.25);
            let guns = box_sdf(lx.abs() - 1.52, ly + 0.15, 0.24, 1.15);
            let aft = box_sdf(lx, ly + 1.85, 1.18, 0.55);
            hull.min(guns).min(aft)
        }
        // Pad 5: Ithorian Verdant-7 Cruiser (smooth organic curved twin shoulder nacelles + ovoid bridge)
        _ => {
            let core = box_sdf(lx, ly + 0.15, 0.72, 1.90) - 0.18;
            let bow_arc = seg_dist(lx.abs(), ly, 0.15, 1.85, 1.52, 0.85) - 0.44;
            let nacelle = seg_dist(lx.abs(), ly, 1.52, 0.85, 1.28, -1.55) - 0.36;
            let stern = (lx * 0.75).hypot(ly + 1.85) - 0.82;
            core.min(bow_arc).min(nacelle).min(stern)
        }
    }
}

/// Renders a bespoke top-down `width x height` RGBA KOTOR II-style map for Citadel Station
/// Module 074 Outer Trade Concourse & 5-Pad Vehicle Yard, matching `m074_map_fields()`
/// pixel-for-pixel identically to `AreaMap::map_pixel`.
pub fn render_m074_map_rgba(width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut rgba = vec![0u8; w * h * 4];
    if w == 0 || h == 0 {
        return rgba;
    }
    let map = AreaMap::of(Some(&m074_map_fields()));
    let sx_img = (tsl_render::minimap::MAP_WIDTH / w as f64) * map.scale[0] as f64;
    let sy_img = (tsl_render::minimap::MAP_HEIGHT / h as f64) * map.scale[1] as f64;
    let ox = map.offset[0] as f64;
    let oy = map.offset[1] as f64;

    let blend_px = |dst: &mut [u8], rgb: [f32; 3], alpha: f32| {
        let a = alpha.clamp(0.0, 1.0);
        for c in 0..3 {
            let v = dst[c] as f32 * (1.0 - a) + rgb[c] * a;
            dst[c] = v.round().clamp(0.0, 255.0) as u8;
        }
        dst[3] = 255;
    };

    const PAD_XS: [f32; 5] = [206.0, 213.0, 220.0, 227.0, 234.0];
    const PAD_Y: f32 = -124.5;
    const SHIP_ACCENTS: [[f32; 3]; 5] = [
        [176.0, 146.0, 96.0],  // Czerka TS-40 utilitarian brass
        [172.0, 114.0, 102.0], // Exchange Viper-K rust crimson
        [188.0, 162.0, 106.0], // Corellian CX-9 brushed gold-steel
        [114.0, 162.0, 206.0], // TSF Aegis-IV patrol blue-silver
        [108.0, 174.0, 148.0], // Ithorian Verdant-7 verdant teal
    ];

    for iy in 0..h {
        let wy = (oy + (iy as f64 + 0.5) * sy_img) as f32;
        for ix in 0..w {
            let wx = (ox + (ix as f64 + 0.5) * sx_img) as f32;
            let idx = (iy * w + ix) * 4;
            let px = &mut rgba[idx..idx + 4];

            // Base dark KOTOR II minimap backdrop with subtle Citadel orbital horizon north of bay
            let mut bg = [10.0f32, 13.0, 17.0];
            if wy > -116.8 {
                let space_t = ((wy + 116.8) / 6.8).clamp(0.0, 1.0);
                let span_t = (1.0 - ((wx - 220.0).abs() / 26.0)).clamp(0.0, 1.0);
                bg = [
                    7.0 + 6.0 * space_t * span_t,
                    12.0 + 16.0 * space_t * span_t,
                    20.0 + 26.0 * space_t * span_t,
                ];
                // Smooth Telos atmospheric curve fading softly across the northern orbital horizon
                let arc_y = -110.8 - 0.0042 * (wx - 220.0) * (wx - 220.0);
                let arc_d = (wy - arc_y).abs();
                let horiz_fade = 1.0 - (((wx - 220.0).abs() - 18.0) / 26.0).clamp(0.0, 1.0);
                let horiz_smooth = horiz_fade * horiz_fade * (3.0 - 2.0 * horiz_fade);
                if arc_d < 1.35 && horiz_smooth > 0.001 {
                    let g = (1.0 - arc_d / 1.35) * 0.30 * horiz_smooth;
                    bg[0] += 36.0 * g;
                    bg[1] += 118.0 * g;
                    bg[2] += 156.0 * g;
                }
                // Deterministic crisp orbital starfield pins
                let h0 = ((ix as u32).wrapping_mul(374_761_393) ^ (iy as u32).wrapping_mul(668_265_263))
                    .wrapping_mul(1_274_126_177);
                if (h0 & 0x1ff) == 0 && (wx - 220.0).abs() < 40.0 {
                    let b = 115.0 + ((h0 >> 9) & 0x3f) as f32;
                    bg = [b * 0.85, b * 0.94, b];
                }
            }
            px[0] = bg[0].round().clamp(0.0, 255.0) as u8;
            px[1] = bg[1].round().clamp(0.0, 255.0) as u8;
            px[2] = bg[2].round().clamp(0.0, 255.0) as u8;
            px[3] = 255;

            // Architectural footprint SDF:
            // - Zone 1 Concourse: X in [206..234], Y in [-154..-136]
            // - South Charter Airlock Vestibule: X in [217.2..222.8], Y in [-155.8..-153.6]
            // - Zone 2 Orbital Apron: X in [202..238], Y in [-136..-116]
            // - Exterior Orbital Guide Pylons flanking launch mouth: X=[202..205.2] & [234.8..238], Y=[-116..-112.5]
            let d_zone1 = box_sdf(wx - 220.0, wy + 145.0, 14.0, 9.0);
            let d_airlock = box_sdf(wx - 220.0, wy + 154.7, 2.8, 1.1);
            let d_zone2 = box_sdf(wx - 220.0, wy + 126.0, 18.0, 10.0);
            let d_room = d_zone1.min(d_airlock).min(d_zone2);

            // Structural interior bulkhead shoulders between Zone 1 and Zone 2 at Y = -136.0
            // (open central 15 m archway spans X in [212.5..227.5])
            let d_div_w = box_sdf(wx - 209.25, wy + 136.0, 3.35, 0.42);
            let d_div_e = box_sdf(wx - 230.75, wy + 136.0, 3.35, 0.42);
            let d_divider = d_div_w.min(d_div_e);

            // Exterior orbital docking guide pylons extending north of the hangar flanks
            let d_pylon_w = box_sdf(wx - 203.8, wy + 114.2, 1.6, 1.8);
            let d_pylon_e = box_sdf(wx - 236.2, wy + 114.2, 1.6, 1.8);
            let d_pylon = d_pylon_w.min(d_pylon_e);

            // Glowing cyan North Launch Bay Forcefield opening spans X in [206.8..233.2] at Y = -116.0
            let in_forcefield_span = (206.8..=233.2).contains(&wx);
            let is_north_forcefield_wall = in_forcefield_span && wy >= -116.15 && d_room > 0.0;

            if d_room <= 0.0 {
                let tile = if (((wx * 1.0).floor() as i32) ^ ((wy * 1.0).floor() as i32)) & 1 == 0 {
                    2.5
                } else {
                    -2.5
                };
                let seam_x = ((wx - wx.floor()) - 0.5).abs() > 0.45;
                let seam_y = ((wy - wy.floor()) - 0.5).abs() > 0.45;
                let seam = if seam_x || seam_y { -4.0 } else { 0.0 };
                let wall_ao = (0.78 + 0.22 * ((-d_room) / 1.1).clamp(0.0, 1.0)).clamp(0.78, 1.0);

                let mut rgb = if wy <= -136.0 {
                    // Zone 1 Trade Concourse: bright Citadel steel-grate floor matching 201tel/207tel
                    [
                        (94.0 + tile + seam) * wall_ao,
                        (98.0 + tile + seam) * wall_ao,
                        (96.0 + tile + seam) * wall_ao,
                    ]
                } else {
                    // Zone 2 Orbital Hangar Apron: heavier industrial steel deck plating
                    [
                        (76.0 + tile + seam) * wall_ao,
                        (82.0 + tile + seam) * wall_ao,
                        (86.0 + tile + seam) * wall_ao,
                    ]
                };

                // --- Zone 1 architectural landmarks ---
                if wy <= -136.0 {
                    // Central north-south concourse promenade deck runner
                    if (wx - 220.0).abs() <= 2.45 && (-154.0..=-136.0).contains(&wy) {
                        rgb[0] += 8.0;
                        rgb[1] += 10.0;
                        rgb[2] += 11.0;
                        if ((wx - 220.0).abs() - 2.28).abs() < 0.14 {
                            rgb = [132.0, 148.0, 152.0];
                        }
                    }
                    // South Charter Airlock floor & green-cyan docking threshold seam at Y = -154.0
                    if wy < -153.75 {
                        rgb = [82.0, 96.0, 96.0];
                        if (wy + 154.0).abs() < 0.22 && (wx - 220.0).abs() < 2.65 {
                            rgb = [94.0, 212.0, 168.0];
                        }
                    }
                    // Daro Talin's West Workshop Bay (X=[206.8..213.6], Y=[-148.5..-139.0])
                    let d_work = box_sdf(wx - 210.2, wy + 143.75, 3.4, 4.75);
                    if d_work <= 0.0 {
                        rgb = [
                            (74.0 + tile * 0.6) * wall_ao,
                            (76.0 + tile * 0.6) * wall_ao,
                            (72.0 + tile * 0.6) * wall_ao,
                        ];
                        // Warm amber workshop safety border along east entrance lip
                        if d_work > -0.24 && wx > 213.1 {
                            rgb = [188.0, 142.0, 68.0];
                        }
                        // Mechanic workbenches + diagnostic hoist bay block
                        let bench = box_sdf(wx - 208.1, wy + 143.8, 0.95, 3.2);
                        let hoist = box_sdf(wx - 211.2, wy + 143.2, 1.05, 1.35);
                        if bench <= 0.0 {
                            rgb = [124.0, 114.0, 98.0];
                        } else if hoist <= 0.0 && hoist > -0.22 {
                            rgb = [166.0, 134.0, 80.0];
                        }
                    }
                    // East Trade Brokerage Desk & Cargo Bay (X=[226.4..233.2], Y=[-148.5..-139.0])
                    let d_brok = box_sdf(wx - 229.8, wy + 143.75, 3.4, 4.75);
                    if d_brok <= 0.0 {
                        rgb = [
                            (74.0 + tile * 0.6) * wall_ao,
                            (80.0 + tile * 0.6) * wall_ao,
                            (86.0 + tile * 0.6) * wall_ao,
                        ];
                        if d_brok > -0.24 && wx < 226.9 {
                            rgb = [98.0, 168.0, 188.0];
                        }
                        let desk = box_sdf(wx - 228.5, wy + 143.8, 0.72, 2.75);
                        let crates = box_sdf(wx - 231.7, wy + 145.8, 0.88, 1.35);
                        if desk <= 0.0 {
                            rgb = [120.0, 144.0, 156.0];
                        } else if crates <= 0.0 {
                            rgb = [110.0, 114.0, 118.0];
                        }
                    }
                    // Center Trade Concourse Terminal octagonal plinth at [220.0, -141.40]
                    let d_term = oct_sdf(wx - 220.0, wy + 141.40, 1.15);
                    if d_term <= 0.0 {
                        rgb = [118.0, 144.0, 154.0];
                        if d_term > -0.20 {
                            rgb = [162.0, 204.0, 214.0];
                        } else if (wx - 220.0).hypot(wy + 141.40) < 0.38 {
                            rgb = [104.0, 228.0, 242.0];
                        }
                    }
                    // Orbital Launch Control Console at [220.0, -136.80]
                    let d_launch = box_sdf(wx - 220.0, wy + 136.80, 2.15, 0.52);
                    if d_launch <= 0.0 {
                        rgb = [108.0, 174.0, 198.0];
                    }
                }

                // Wide North Archway threshold deck markings at Y = -136.0 (X in [212.5..227.5])
                if (wy + 136.0).abs() < 0.24 && (212.5..=227.5).contains(&wx) {
                    rgb = [128.0, 152.0, 158.0];
                }

                // --- Zone 2: 5-Pad Orbital Vehicle Display Apron ---
                if wy > -136.0 {
                    // South apron hazard taxiway stripe along Y = -131.6
                    if (wy + 131.6).abs() < 0.16 && (204.0..=236.0).contains(&wx) {
                        let stripe = ((wx * 1.4).floor() as i32) & 1 == 0;
                        rgb = if stripe { [176.0, 136.0, 66.0] } else { [64.0, 68.0, 72.0] };
                    }
                    // 5 individual landing pads + distinct top-down craft silhouettes
                    for (pad_idx, &pad_x) in PAD_XS.iter().enumerate() {
                        let lx = wx - pad_x;
                        let ly = wy - PAD_Y;
                        let d_pad = box_sdf(lx, ly, 2.75, 4.15);
                        if d_pad <= 0.0 {
                            rgb = [52.0 + tile * 0.4, 58.0 + tile * 0.4, 64.0 + tile * 0.4];
                            // Chamfered corner amber landing brackets
                            let near_edge = d_pad > -0.22;
                            let near_corner = lx.abs() > 1.55 || ly.abs() > 2.85;
                            if near_edge && near_corner {
                                rgb = [196.0, 148.0, 68.0];
                            } else if near_edge {
                                rgb = [94.0, 108.0, 118.0];
                            } else if lx.abs() < 0.09 || ly.abs() < 0.09 {
                                rgb = [66.0, 74.0, 82.0];
                            }
                            // Top-down silhouette of the parked showcase orbital vehicle
                            let d_ship = m074_ship_sdf(pad_idx, lx, ly);
                            if d_ship <= 0.0 {
                                let acc = SHIP_ACCENTS[pad_idx];
                                let body_hi = if d_ship > -0.18 { 1.16 } else { 0.92 };
                                rgb = [
                                    (acc[0] * body_hi).min(235.0),
                                    (acc[1] * body_hi).min(235.0),
                                    (acc[2] * body_hi).min(235.0),
                                ];
                            }
                        }
                    }
                }

                // Interior bulkhead divider shoulders between Zone 1 and Zone 2
                if d_divider <= 0.0 {
                    rgb = [208.0, 212.0, 206.0];
                } else if d_divider <= 0.36 {
                    let sh = (1.0 - d_divider / 0.36) * 0.55;
                    rgb[0] *= 1.0 - sh;
                    rgb[1] *= 1.0 - sh;
                    rgb[2] *= 1.0 - sh;
                }

                blend_px(px, rgb, 1.0);
            } else if !is_north_forcefield_wall && d_room <= 0.44 {
                // Crisp KOTOR II bright architectural wall outline (~2.5 px)
                let t = if d_room < 0.28 {
                    1.0
                } else {
                    1.0 - ((d_room - 0.28) / 0.16)
                };
                blend_px(px, [210.0, 214.0, 208.0], t);
            } else if !is_north_forcefield_wall && d_room <= 1.05 {
                // Soft dark charcoal drop shadow outside the room walls matching retail rooms
                let t = (1.0 - (d_room - 0.44) / 0.61) * 0.78;
                blend_px(px, [8.0, 10.0, 12.0], t);
            }

            // Exterior orbital docking pylons flanking the launch bay
            if d_pylon <= 0.0 && wy > -116.0 {
                blend_px(px, [56.0, 64.0, 72.0], 0.92);
            } else if d_pylon > 0.0 && d_pylon <= 0.32 && wy > -116.0 {
                let t = 1.0 - d_pylon / 0.32;
                blend_px(px, [170.0, 180.0, 186.0], t * 0.9);
            }

            // Glowing Cyan North Launch Bay Forcefield across X in [206.8..233.2] at Y = -116.0
            if (206.2..=233.8).contains(&wx) {
                let dy_ff = (wy + 116.0).abs();
                if in_forcefield_span && dy_ff <= 1.85 {
                    let shimmer = 0.88 + 0.12 * ((wx * 1.8).sin());
                    if dy_ff <= 0.30 {
                        blend_px(px, [170.0, 248.0, 255.0], 0.96);
                    } else if dy_ff <= 0.65 {
                        let t = 1.0 - (dy_ff - 0.30) / 0.35;
                        blend_px(px, [66.0, 218.0, 255.0], (0.35 + 0.55 * t) * shimmer);
                    } else {
                        let t = 1.0 - (dy_ff - 0.65) / 1.20;
                        blend_px(px, [38.0, 178.0, 238.0], t * t * 0.42 * shimmer);
                    }
                    // Field emitter rib ticks along the containment barrier
                    let rib = ((wx - 206.8) % 4.4).abs();
                    if (rib < 0.22 || rib > 4.18) && dy_ff <= 0.42 {
                        blend_px(px, [224.0, 252.0, 255.0], 0.92);
                    }
                }
                // Heavy armored bulkhead field emitter pylons at X = 206.8 and X = 233.2
                if ((wx - 206.8).abs() < 0.48 || (wx - 233.2).abs() < 0.48) && dy_ff < 0.58 {
                    blend_px(px, [218.0, 228.0, 234.0], 1.0);
                }
            }
        }
    }

    rgba
}

/// Ensures the procedural `512x256` KOTOR II map texture `lbl_map_m074` is registered in `w.host`
/// (100% idempotent, suppressed in Classic Vanilla mode, never touches disk).
pub fn ensure_m074_minimap_texture(w: &mut MemWorld<crate::gui::ResHost>) {
    if tsl_sim::server::is_classic_vanilla_only() {
        return;
    }
    if w.host.texture_exists(M074_MAP_TEXTURE) {
        return;
    }
    let rgba = render_m074_map_rgba(512, 256);
    w.host.set_picture(M074_MAP_TEXTURE, 512, 256, &rgba);
}

/// Exact retail `207tel.are` `Map` struct parameters (`MapResX=6`, `NorthAxis=0`) used to project
/// the 2-Chamber Underground Fight Dojo (Lobby/Gym + East Archway + 10m UFC Octagon) onto
/// `lbl_map207tel` pixel-for-pixel identically to `AreaMap::map_pixel`.
const TEL207_MAP_WORLD: [f32; 4] = [7.8, -13.35, 15.66, -27.05];
const TEL207_MAP_FRAC: [f32; 4] = [0.417, 0.192, 0.53, 0.568];

/// Canonical 2-Chamber Underground Fight Dojo map geometry for `207tel` (synced 1:1 with the
/// Secret Bookcase doorway, Chamber 1 Lobby/Workout Gym, East Archway, and Chamber 2 10m UFC Octagon):
/// - Secret Bookcase Doorway: `X = 28.80, Y = -19.30`
/// - Chamber 1 Lobby / Workout Gym: `X in [24.0..33.6], Y in [-18.8..-11.2]`
/// - East Connecting Archway: `X = 33.6, Y in [-15.1..-11.9]`
/// - Chamber 2 Enlarged ~10.0m UFC Octagon: center `[39.20, -13.50]`, apothem `5.00 m`
pub const TEL207_DOJO_DOOR_XY: [f32; 2] = [28.80, -19.30];
pub const TEL207_DOJO_LOBBY_CENTER: [f32; 2] = [28.80, -15.00];
pub const TEL207_DOJO_LOBBY_HALF: [f32; 2] = [4.80, 3.80];
pub const TEL207_DOJO_ARCH_CENTER: [f32; 2] = [33.95, -13.50];
pub const TEL207_DOJO_ARCH_HALF: [f32; 2] = [0.95, 1.60];
pub const TEL207_DOJO_OCT_CENTER: [f32; 2] = [39.20, -13.50];
pub const TEL207_DOJO_OCT_APOTHEM: f32 = 5.00;

fn oct_sdf(x: f32, y: f32, apothem: f32) -> f32 {
    let ax = x.abs();
    let ay = y.abs();
    let diag = (ax + ay) * std::f32::consts::FRAC_1_SQRT_2;
    ax.max(ay).max(diag) - apothem
}

fn box_sdf(x: f32, y: f32, hx: f32, hy: f32) -> f32 {
    let dx = x.abs() - hx;
    let dy = y.abs() - hy;
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0)
}

fn tel207_area_map() -> AreaMap {
    let fields = tsl_render::minimap::MapFields {
        res_x: 6,
        north_axis: 0,
        world: TEL207_MAP_WORLD,
        map: [
            tsl_render::minimap::map_point(TEL207_MAP_FRAC[0], tsl_render::minimap::MAP_WIDTH),
            tsl_render::minimap::map_point(TEL207_MAP_FRAC[1], tsl_render::minimap::MAP_HEIGHT),
            tsl_render::minimap::map_point(TEL207_MAP_FRAC[2], tsl_render::minimap::MAP_WIDTH),
            tsl_render::minimap::map_point(TEL207_MAP_FRAC[3], tsl_render::minimap::MAP_HEIGHT),
        ],
        zoom: 1,
    };
    AreaMap::of(Some(&fields))
}

/// Composites the `207tel` 2-Chamber Underground Fight Dojo (Secret Bookcase doorway + Chamber 1
/// Lobby/Workout Gym + East Connecting Archway + Chamber 2 Enlarged 10m UFC Octagon) directly
/// onto a top-down `width x height` RGBA image of `lbl_map207tel` in authentic KOTOR II minimap
/// style (matching `207tel`'s steel-grate floor fill, gym training mat, recessed octagon fight
/// canvas & ochre cage border, crisp bright white wall outline with soft outer drop-shadow, and
/// cleanly opened doorway mouth into the Swoop Lounge north wall).
pub fn composite_207tel_ring_on_map_rgba(rgba: &mut [u8], width: u32, height: u32) {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return;
    }
    let map = tel207_area_map();
    let [door_x, door_y] = TEL207_DOJO_DOOR_XY;
    let [lob_cx, lob_cy] = TEL207_DOJO_LOBBY_CENTER;
    let [lob_hx, lob_hy] = TEL207_DOJO_LOBBY_HALF;
    let [arch_cx, arch_cy] = TEL207_DOJO_ARCH_CENTER;
    let [arch_hx, arch_hy] = TEL207_DOJO_ARCH_HALF;
    let [oct_cx, oct_cy] = TEL207_DOJO_OCT_CENTER;
    let oct_ap = TEL207_DOJO_OCT_APOTHEM;

    let corr_hw = 1.45f32;
    let corr_y_min = -20.52f32; // reaches fully past retail Swoop Lounge north white outline to open doorway cleanly
    let corr_y_max = lob_cy - lob_hy + 0.45;
    let corr_cy = 0.5 * (corr_y_min + corr_y_max);
    let corr_hy = 0.5 * (corr_y_max - corr_y_min);

    // Tight world bounding box enclosing Chamber 1 Lobby, Secret Bookcase corridor, Archway & Chamber 2 Octagon.
    let wx_min = (lob_cx - lob_hx).min(oct_cx - oct_ap) - 1.2;
    let wx_max = (lob_cx + lob_hx).max(oct_cx + oct_ap) + 1.2;
    let wy_min = -20.56f32;
    let wy_max = (lob_cy + lob_hy).max(oct_cy + oct_ap) + 1.2;

    let sx_img = (tsl_render::minimap::MAP_WIDTH / w as f64) * map.scale[0] as f64;
    let sy_img = (tsl_render::minimap::MAP_HEIGHT / h as f64) * map.scale[1] as f64;
    let ox = map.offset[0] as f64;
    let oy = map.offset[1] as f64;

    let ix0 = (((wx_min as f64 - ox) / sx_img).floor() as i32).clamp(0, w as i32 - 1) as usize;
    let ix1 = (((wx_max as f64 - ox) / sx_img).ceil() as i32).clamp(0, w as i32 - 1) as usize;
    let iy_a = (((wy_max as f64 - oy) / sy_img).floor() as i32).clamp(0, h as i32 - 1) as usize;
    let iy_b = (((wy_min as f64 - oy) / sy_img).ceil() as i32).clamp(0, h as i32 - 1) as usize;
    let (iy0, iy1) = (iy_a.min(iy_b), iy_a.max(iy_b));

    let blend_px = |dst: &mut [u8], rgb: [f32; 3], alpha: f32| {
        let a = alpha.clamp(0.0, 1.0);
        for c in 0..3 {
            let v = dst[c] as f32 * (1.0 - a) + rgb[c] * a;
            dst[c] = v.round().clamp(0.0, 255.0) as u8;
        }
        dst[3] = 255;
    };

    for iy in iy0..=iy1 {
        let wy = (oy + (iy as f64 + 0.5) * sy_img) as f32;
        for ix in ix0..=ix1 {
            let wx = (ox + (ix as f64 + 0.5) * sx_img) as f32;
            let d_corr = box_sdf(wx - door_x, wy - corr_cy, corr_hw, corr_hy);
            let d_lobby = box_sdf(wx - lob_cx, wy - lob_cy, lob_hx, lob_hy);
            let d_arch = box_sdf(wx - arch_cx, wy - arch_cy, arch_hx, arch_hy);
            let d_oct = oct_sdf(wx - oct_cx, wy - oct_cy, oct_ap);
            let d_room = d_corr.min(d_lobby).min(d_arch).min(d_oct);
            let idx = (iy * w + ix) * 4;
            let px = &mut rgba[idx..idx + 4];

            // South of the Swoop Lounge north wall (`wy < -19.46`): ONLY punch open the
            // secret bookcase doorway floor so we erase the retail white wall stroke across the
            // opening without painting any wall line inside the Swoop Lounge!
            if wy < -19.46 {
                if d_corr <= 0.0 {
                    let gx = ((wx * 2.0).floor() as i32 + (wy * 2.0).floor() as i32) & 1;
                    let g = if gx == 0 { 91.0 } else { 85.0 };
                    let edge_t = ((-d_corr) / 0.20).clamp(0.0, 1.0);
                    blend_px(px, [g, g + 2.0, g - 1.0], edge_t);
                }
                continue;
            }

            if d_room <= 0.0 {
                // Inside floor: authentic 207tel brushed steel-grate slate matching Swoop Lounge!
                let grid = if (((wx * 2.0).floor() as i32) ^ ((wy * 2.0).floor() as i32)) & 1 == 0 {
                    3.0
                } else {
                    -3.0
                };
                let wall_ao = (0.78 + 0.22 * ((-d_room) / 0.65).clamp(0.0, 1.0)).clamp(0.78, 1.0);
                let mut rgb = [
                    (92.0 + grid) * wall_ao,
                    (94.0 + grid) * wall_ao,
                    (90.0 + grid) * wall_ao,
                ];

                // Chamber 1 Lobby / Workout Gym details (`X in [24.0..33.6], Y in [-18.8..-11.2]`)
                if d_lobby <= 0.0 && d_oct > 0.0 {
                    // Subtle sparring / workout gym floor mat on the west half
                    let d_mat = box_sdf(wx - 26.55, wy + 14.95, 1.85, 2.35);
                    if d_mat <= 0.0 {
                        rgb = [
                            (76.0 + grid * 0.5) * wall_ao,
                            (82.0 + grid * 0.5) * wall_ao,
                            (84.0 + grid * 0.5) * wall_ao,
                        ];
                        if d_mat > -0.18 {
                            rgb = [132.0, 114.0, 82.0];
                        }
                    }
                    // Subtle north-wall gym training rack / heavy-bag footprint markers
                    let d_rack = box_sdf(wx - 30.8, wy + 11.85, 1.65, 0.35);
                    if d_rack <= 0.0 {
                        rgb = [118.0, 120.0, 116.0];
                    }
                    // Announcer / fighter registration bench near SE Lobby corner
                    let d_desk = box_sdf(wx - 31.7, wy + 17.85, 1.15, 0.42);
                    if d_desk <= 0.0 {
                        rgb = [122.0, 116.0, 102.0];
                    }
                }

                // Chamber 2 Enlarged 10m UFC Octagon fight-canvas mat + ochre cage ring + center emblem
                if d_oct <= -0.32 {
                    rgb = [
                        (74.0 + grid * 0.55) * wall_ao,
                        (78.0 + grid * 0.55) * wall_ao,
                        (77.0 + grid * 0.55) * wall_ao,
                    ];
                    // Weathered ochre octagonal cage boundary ring
                    let ring_dist = (d_oct + 0.56).abs();
                    if ring_dist < 0.20 {
                        let t = 1.0 - (ring_dist / 0.20);
                        rgb[0] = rgb[0] * (1.0 - t * 0.70) + 162.0 * (t * 0.70);
                        rgb[1] = rgb[1] * (1.0 - t * 0.70) + 118.0 * (t * 0.70);
                        rgb[2] = rgb[2] * (1.0 - t * 0.70) + 60.0 * (t * 0.70);
                    }
                    // Center UFC pit emblem ring + subtle inner hub dot
                    let r = (wx - oct_cx).hypot(wy - oct_cy);
                    let hub = (r - 1.25).abs();
                    if hub < 0.17 {
                        let t = 1.0 - (hub / 0.17);
                        rgb[0] = rgb[0] * (1.0 - t * 0.62) + 144.0 * (t * 0.62);
                        rgb[1] = rgb[1] * (1.0 - t * 0.62) + 132.0 * (t * 0.62);
                        rgb[2] = rgb[2] * (1.0 - t * 0.62) + 104.0 * (t * 0.62);
                    } else if r < 0.34 {
                        rgb = [118.0, 108.0, 92.0];
                    }
                }

                // Crisp subtle Secret Bookcase doorway threshold seam at `door_y` (`-19.30`)
                if (wy - door_y).abs() < 0.13 && (wx - door_x).abs() <= corr_hw {
                    rgb = [156.0, 144.0, 120.0];
                }
                // Crisp subtle East Archway threshold seam between Lobby and Octagon (`X = 33.90`)
                if (wx - 33.90).abs() < 0.13 && (wy - arch_cy).abs() <= arch_hy {
                    rgb = [146.0, 160.0, 156.0];
                }

                blend_px(px, rgb, 1.0);
            } else if d_room <= 0.34 {
                // Crisp KOTOR II bright light-grey/white architectural wall outline (~2 px)
                let t = if d_room < 0.22 {
                    1.0
                } else {
                    1.0 - ((d_room - 0.22) / 0.12)
                };
                blend_px(px, [206.0, 208.0, 202.0], t);
            } else if d_room <= 0.78 {
                // Soft dark charcoal drop shadow outside the room walls matching retail rooms
                let t = (1.0 - (d_room - 0.34) / 0.44) * 0.78;
                blend_px(px, [14.0, 16.0, 18.0], t);
            }
        }
    }
}

/// Ensures `lbl_map207tel` in `w.host` has the 2-Chamber Underground Fight Dojo (Lobby/Workout Gym
/// + East Archway + 10m UFC Octagon) composited onto its in-memory RGBA texture (100% idempotent,
/// suppressed in Classic Vanilla mode, never modifies retail files on disk). Used by BOTH HUD
/// minimap (`gui_hud.rs`) AND full Area Map (`map_hider.rs`).
pub fn ensure_207tel_minimap_overlay(w: &mut MemWorld<crate::gui::ResHost>, area: &str) {
    if !area.eq_ignore_ascii_case("207tel") || tsl_sim::server::is_classic_vanilla_only() {
        return;
    }
    let Some(loaded) = w.host.texture("lbl_map207tel") else {
        return;
    };
    let width = loaded.texture.width;
    let height = loaded.texture.height;
    let Ok(bottom_up) = loaded.texture.rgba(0, 0) else {
        return;
    };
    let row_bytes = width as usize * 4;
    if row_bytes == 0 || bottom_up.len() < row_bytes * height as usize {
        return;
    }
    // Convert TPC bottom-up rows to top-down rows (`ResHost::set_picture` flips back to bottom-up).
    let mut top_down: Vec<u8> = bottom_up
        .chunks_exact(row_bytes)
        .rev()
        .flatten()
        .copied()
        .collect();
    // Idempotency check: retail `lbl_map207tel` at BOTH Chamber 1 Lobby center and Chamber 2
    // Octagon center is dark background (< 45 luma); once composited, both floors are >= 60.
    let map = tel207_area_map();
    let probe_painted = |wx: f32, wy: f32| -> bool {
        let (ok, px, py) = map.map_pixel(wx, wy);
        if !ok {
            return false;
        }
        let ix = ((px as usize * width as usize) / 588).min(width as usize - 1);
        let iy = ((py as usize * height as usize) / 294).min(height as usize - 1);
        let pi = (iy * width as usize + ix) * 4;
        top_down[pi] >= 60 && top_down[pi + 1] >= 60
    };
    if probe_painted(TEL207_DOJO_LOBBY_CENTER[0], TEL207_DOJO_LOBBY_CENTER[1])
        && probe_painted(TEL207_DOJO_OCT_CENTER[0], TEL207_DOJO_OCT_CENTER[1])
    {
        return;
    }
    composite_207tel_ring_on_map_rgba(&mut top_down, width, height);
    w.host.set_picture("lbl_map207tel", width, height, &top_down);
}

/// Vanilla KOTOR II-authentic bright green area transition doorway bar colour for dynamic map
/// overlays.
pub const TRANSITION_LINE_GREEN: [f32; 3] = [0.16, 0.92, 0.24];

/// A world-space doorway transition segment rendered as a crisp green transition bar on the HUD
/// minimap (`gui_hud.rs`) and full Area Map (`map_hider.rs`), directly over `lbl_map<module>` and
/// underneath fog-of-war so unexplored rooms conceal it naturally.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapTransition {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub thickness_map588: f32,
}

impl MapTransition {
    /// Projects this world-space doorway segment into a viewport-local `[x, y, w, h]` rectangle
    /// clipped to `(0, 0, clip.0, clip.1)`. Returns `None` when off-map or fully clipped out.
    pub fn rect_in_viewport(
        &self,
        map: &AreaMap,
        map_origin: (i32, i32),
        map_size: (i32, i32),
        clip: (i32, i32),
    ) -> Option<[i32; 4]> {
        if !map.has_map() || map_size.0 <= 0 || map_size.1 <= 0 || clip.0 <= 0 || clip.1 <= 0 {
            return None;
        }
        let (ok0, ax, ay) = map.map_pixel(self.a[0], self.a[1]);
        let (ok1, bx, by) = map.map_pixel(self.b[0], self.b[1]);
        if !ok0 || !ok1 {
            return None;
        }
        let sx = map_size.0 as f64 / tsl_render::minimap::MAP_WIDTH;
        let sy = map_size.1 as f64 / tsl_render::minimap::MAP_HEIGHT;
        let x0 = map_origin.0 + (ax as f64 * sx).round() as i32;
        let y0 = map_origin.1 + (ay as f64 * sy).round() as i32;
        let x1 = map_origin.0 + (bx as f64 * sx).round() as i32;
        let y1 = map_origin.1 + (by as f64 * sy).round() as i32;
        let (rx0, ry0, rx1, ry1) = if (x1 - x0).abs() >= (y1 - y0).abs() {
            let t = ((self.thickness_map588 as f64 * sy).round() as i32).max(3);
            let cy = (y0 + y1) / 2;
            let lx0 = x0.min(x1);
            let lx1 = x0.max(x1).max(lx0 + 4);
            (lx0, cy - t / 2, lx1, cy - t / 2 + t)
        } else {
            let t = ((self.thickness_map588 as f64 * sx).round() as i32).max(3);
            let cx = (x0 + x1) / 2;
            let ly0 = y0.min(y1);
            let ly1 = y0.max(y1).max(ly0 + 4);
            (cx - t / 2, ly0, cx - t / 2 + t, ly1)
        };
        let cx0 = rx0.clamp(0, clip.0);
        let cy0 = ry0.clamp(0, clip.1);
        let cx1 = rx1.clamp(0, clip.0);
        let cy1 = ry1.clamp(0, clip.1);
        (cx1 > cx0 && cy1 > cy0).then_some([cx0, cy0, cx1 - cx0, cy1 - cy0])
    }
}

/// Dynamic green area-transition bars for Project Redemption additions that are not baked into
/// retail `lbl_map<module>.tpc` textures. (`207tel`'s Telos Dueling Ring is now physically
/// connected via a flush internal `DOR_TEL14` blast door and rendered directly onto `lbl_map207tel`
/// as an adjoining octagonal room, so no fake teleport green bars are overlaid over empty void.)
pub fn area_transitions_for_module(_area: &str, _live_server: Option<&tsl_sim::server::Server>) -> Vec<MapTransition> {
    Vec::new()
}

fn draw_transitions(w: &mut MemWorld<crate::gui::ResHost>, h: &Hider) -> Res<()> {
    let (Some(map), false) = (h.map.as_ref(), h.transitions.is_empty()) else { return Ok(()) };
    if !map.has_map() {
        return Ok(());
    }
    let m = w.manager;
    let size = (w.r16(m + tsl_gui::obj::manager::WIDTH)? as i16 as i32, w.r16(m + tsl_gui::obj::manager::HEIGHT)? as i16 as i32);
    let map_size = extent(ratios(size));
    let green = w.scratch(12)?;
    for (i, c) in TRANSITION_LINE_GREEN.iter().enumerate() {
        w.wf32(green + 4 * i as u32, *c)?;
    }
    let one = 1f32.to_bits();
    for tr in &h.transitions {
        if let Some([rx, ry, rw, rh]) = tr.rect_in_viewport(map, (0, 0), map_size, map_size)
            && w.ccall(port::F_AUR_OPEN_VIEWPORT, &[rx as u32, ry as u32, rw as u32, rh as u32, green, 0, one])? != 0
        {
            w.ccall(port::F_AUR_CLOSE_VIEWPORT, &[])?;
        }
    }
    Ok(())
}

/// The map screen's virtual method after the panel's draw: a viewport (unfilled) over LBL_Map's
/// screen rectangle `label` (x, y, w, h: the 640 x 480 offset of an unstretched panel already in it), and in
/// it the picture's Draw (`image`, the screen's CSWGuiImage) and the ported hider Draw, both with alpha 1, the
/// viewport closed. The draws it made (the GUI memory's, from this call on). The note list is the notes last
/// added first, as InitializeMapNotes' AddHead leaves it.
pub fn draw_object(w: &mut MemWorld<crate::gui::ResHost>, object: u32, image: Option<u32>, h: &Hider, label: (i32, i32, i32, i32)) -> Res<Vec<Draw>> {
    let mark = w.draws.len();
    let unfilled = w.scratch(12)?;
    for i in 0..3 {
        w.wf32(unfilled + 4 * i, -1.0)?;
    }
    let one = 1f32.to_bits();
    let opened = w.ccall(port::F_AUR_OPEN_VIEWPORT, &[label.0 as u32, label.1 as u32, label.2 as u32, label.3 as u32, unfilled, 0, one])?;
    if opened != 0 {
        if let Some(image) = image {
            w.vcall(image, V_IMAGE_DRAW, &[one])?;
        }
        draw_transitions(w, h)?;
        let notes: Vec<ListNote> = h.notes.iter().rev().map(|n| ListNote { id: n.id, waypoint: Some(Waypoint { position: n.position, enabled: n.enabled }) }).collect();
        let current = h.current.map(|i| h.notes.len() - 1 - i);
        let party = Some(h.party.min(255) as u8);
        let f = Frame { map: h.map.as_ref(), notes: &notes, current, party, cover_in_pixels: true };
        port::draw(w, object, one, &f)?;
        w.ccall(port::F_AUR_CLOSE_VIEWPORT, &[])?;
    }
    w.reset_scratch();
    Ok(w.draws.split_off(mark))
}

/// A map note as the screen keeps it (InitializeMapNotes' list entry and what Draw reads of the waypoint).
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub position: [f32; 3],
    pub enabled: bool,
    pub text: Vec<u8>,
}

/// What the hider draws from: the module's map, the notes in the area's object order, the party's map
/// pixels (the leader first) and their map yaws (both the area map's: AreaMap::members, AreaMap::facing).
#[derive(Clone, Debug, Default)]
pub struct Hider {
    pub map: Option<AreaMap>,
    pub notes: Vec<Note>,
    pub party: usize,
    /// The current note: an index into `notes`.
    pub current: Option<usize>,
    /// Dynamic green area transition bars drawn directly on the map below fog-of-war.
    pub transitions: Vec<MapTransition>,
}

/// One of the buttons Draw lays over the notes: the note's index in [`Hider::notes`], its extent in the hider's
/// pixels, and its place in the pool (None: the current note's own button, which has no click handler).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoteButton {
    pub note: usize,
    pub rect: [i32; 4],
    pub pool: Option<usize>,
}

/// : 1 (notes must be enabled and explored; the console's RevealMap clears it).
const STRICT: bool = true;

impl Hider {
    fn note_visible(&self, n: &Note) -> Option<(i32, i32)> {
        let map = self.map.as_ref()?;
        if (!n.enabled && STRICT) || (!map.is_world_point_explored(n.position[0], n.position[1]) && STRICT) {
            return None;
        }
        let (ok, px, py) = map.map_pixel(n.position[0], n.position[1]);
        ok.then_some((px, py))
    }

    /// The hider for a map and its notes, the current note as InitializeMapNotes leaves it: the first, in the
    /// area's object order, that is enabled and explored.
    pub fn new(map: Option<AreaMap>, notes: Vec<Note>, party: usize) -> Hider {
        let mut h = Hider { map, notes, party, current: None, transitions: Vec::new() };
        h.current = h.map.as_ref().and_then(|m| h.notes.iter().position(|n| n.enabled && m.is_world_point_explored(n.position[0], n.position[1])));
        h
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    /// (`forward`: the next note, towards the list's tail) and (the previous): the list is
    /// the notes last added first, so the tail is the lower index of the area's order; from the current note, round
    /// the ring, the first note enabled and explored becomes the current one. With no current note, or
    /// none but itself, nothing changes. The new current note's text is returned.
    pub fn step(&mut self, forward: bool) -> Option<&Note> {
        let (cur, map) = (self.current?, self.map.as_ref()?);
        let n = self.notes.len();
        let advance = |i: usize| if forward { (i + n - 1) % n } else { (i + 1) % n };
        let mut at = advance(cur);
        while at != cur {
            let note = &self.notes[at];
            if note.enabled && map.is_world_point_explored(note.position[0], note.position[1]) {
                self.current = Some(at);
                break;
            }
            at = advance(at);
        }
        self.current.and_then(|i| self.notes.get(i))
    }

    pub fn buttons(&self, ratio: (f32, f32), scale: f32) -> Vec<NoteButton> {
        let current = self.current();
        let mut out = Vec::new();
        let at = |n: &Note, size: f64| self.note_visible(n).map(|p| quad(scaled(p, ratio), scale, size));
        if let Some(i) = current
            && let Some(rect) = at(&self.notes[i], CURRENT_NOTE)
        {
            out.push(NoteButton { note: i, rect, pool: None });
        }
        let mut pool = 0;
        for (i, n) in self.notes.iter().enumerate().rev() {
            if Some(i) == current {
                continue;
            }
            if let Some(rect) = at(n, NOTE) {
                out.push(NoteButton { note: i, rect, pool: Some(pool) });
                pool += 1;
            }
        }
        out
    }

    /// CSWGuiMapHider::HitCheckMouse for the point (`x`, `y`) in the panel's pixels with the hider's own
    /// extent `[left, top, width, height]`: outside it (the edges count in) nothing; else the point made local to the
    /// hider goes to the current note's button first (its HitCheck, a rectangle with both ends in), then the pool's
    /// buttons in order, and the first that holds it is the answer.
    pub fn hit_check(&self, extent: [i32; 4], x: i32, y: i32, ratio: (f32, f32), scale: f32) -> Option<NoteButton> {
        if x < extent[0] || extent[0] + extent[2] < x || y < extent[1] || extent[1] + extent[3] < y {
            return None;
        }
        let (lx, ly) = (x - extent[0], y - extent[1]);
        self.buttons(ratio, scale).into_iter().find(|b| lx >= b.rect[0] && lx <= b.rect[0] + b.rect[2] && ly >= b.rect[1] && ly <= b.rect[1] + b.rect[3])
    }

    /// (the click's last step): the list entry with this object id becomes the current note
    /// an id that is not in the list changes nothing. Returns whether one was found.
    pub fn make_current(&mut self, id: u32) -> bool {
        match self.notes.iter().position(|n| n.id == id) {
            Some(i) => {
                self.current = Some(i);
                true
            }
            None => false,
        }
    }
}

/// The hider's data for the module the runner holds: CSWSAreaMap from the area's .are `Map` struct (only when
/// `lbl_map<module>` exists: LoadAreaHeader), the explored bits of the save's GIT, the party members' map pixels
/// and the leader's yaw (UpdateMapData's SetPartyMemberWorldLocation / Orientation), and InitializeMapNotes' list.
pub fn of_runner(w: &mut tsl_gui::mem::MemWorld<crate::gui::ResHost>, r: &tsl_sim::script::Runner, has_picture: bool) -> Hider {
    use tsl_world::ObjectId;
    let server = &r.server;
    if has_picture && runner_in_module_074(r) {
        let mut map = AreaMap::of(Some(&m074_map_fields()));
        map.explore_all();
        let party = &server.party.creatures;
        for (i, &id) in party.iter().take(3).enumerate() {
            if let Some(c) = server.area.as_ref().and_then(|a| a.creature(ObjectId(id))) {
                let p = c.data.object.position();
                map.set_member_location(i, p[0], p[1]);
                if i == 0 {
                    map.set_member_orientation(0, c.data.object.orientation());
                }
            }
        }
        let notes = vec![
            Note {
                id: 0x0074_0001,
                position: tsl_sim::citadel_hangar_shop::YARD_EXIT_POS,
                enabled: true,
                text: b"South Charter Airlock (Exit to Citadel Station)".to_vec(),
            },
            Note {
                id: 0x0074_0002,
                position: tsl_sim::citadel_hangar_shop::YARD_MECHANIC_POS,
                enabled: true,
                text: b"Daro Talin - Chief Orbital Mechanic & Workshop".to_vec(),
            },
            Note {
                id: 0x0074_0003,
                position: tsl_sim::citadel_hangar_shop::YARD_TERMINAL_POS,
                enabled: true,
                text: b"Vehicle Sales & Upgrade Bay Terminal".to_vec(),
            },
            Note {
                id: 0x0074_0004,
                position: tsl_sim::citadel_hangar_shop::YARD_LAUNCH_POS,
                enabled: true,
                text: b"Orbital Launch Pad Control".to_vec(),
            },
            Note {
                id: 0x0074_0005,
                position: [220.0, -124.5, tsl_sim::citadel_hangar_shop::YARD_Z],
                enabled: true,
                text: b"5-Pad Orbital Vehicle Display Apron".to_vec(),
            },
        ];
        return Hider::new(Some(map), notes, party.len());
    }
    let are = tsl_formats::ResType::from_extension("are")
        .and_then(|ext| server.resman.read(&server.module.entry_area, ext).ok().flatten())
        .and_then(|d| tsl_formats::gff::Gff::parse(&d).ok());
    let fields = if has_picture { are.and_then(|g| tsl_render::minimap::map_fields(&g.root)) } else { None };
    let mut map = AreaMap::of(fields.as_ref());
    if let Some(m) = server.area_map.as_ref().filter(|m| !m.data.is_empty()) {
        map.load_saved(&m.data, m.res_x, m.res_y);
    } else if let Some(dir) = server.save_dir.as_ref()
        && let Ok(save) = tsl_formats::save::Save::open(dir)
        && let Some(module) = save
            .game
            .as_ref()
            .and_then(|g| g.module(&server.module.name).ok().flatten())
            .or_else(|| {
                save.info
                    .as_ref()
                    .is_some_and(|i| i.last_module.eq_ignore_ascii_case(&server.module.name))
                    .then(|| save.current_module().ok().flatten())
                    .flatten()
            })
        && let Ok(Some(git)) = module.git()
        && let Some((data, rx, ry)) = tsl_render::minimap::saved_explored(&git.root)
    {
        map.load_saved(&data, rx, ry);
    }
    let party = &server.party.creatures;
    for (i, &id) in party.iter().take(3).enumerate() {
        if let Some(c) = server.area.as_ref().and_then(|a| a.creature(ObjectId(id))) {
            let p = c.data.object.position();
            map.set_member_location(i, p[0], p[1]);
            if i == 0 {
                map.set_member_orientation(0, c.data.object.orientation());
            }
        }
    }
    let mut notes = Vec::new();
    if let Some(a) = server.area.as_ref() {
        let mut ids: Vec<_> = a.objects.keys().copied().collect();
        ids.sort();
        for id in ids {
            if let Some(tsl_sim::Thing::Waypoint(wp)) = a.objects.get(&id)
                && wp.has_map_note != 0
            {
                notes.push(Note { id: id.0, position: wp.object.position(), enabled: wp.map_note_enabled != 0, text: crate::menu_data::loc_text(&w.host, &wp.map_note) });
            }
        }
    }
    let mut h = Hider::new(Some(map), notes, party.len());
    let area_name = if !server.module.entry_area.is_empty() { &server.module.entry_area } else { &server.module.name };
    h.transitions = area_transitions_for_module(area_name, Some(server));
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(res_x: i32, res_y: i32, bits: &[u32]) -> AreaMap {
        let mut m = AreaMap::new();
        m.res_x = res_x;
        m.res_y = res_y;
        m.explored = bits.to_vec();
        m
    }

    #[test]
    fn the_ratios_are_the_managers_size_over_800_by_600() {
        assert_eq!(ratios((800, 600)), (1.0, 1.0));
        assert_eq!(ratios((1280, 720)), (1.6, 1.2));
        assert_eq!(extent(ratios((800, 600))), (588, 294));
        // ftol truncates: 1.6 x 588 = 940.8.
        assert_eq!(extent(ratios((1280, 720))), (940, 352));
    }

    #[test]
    fn an_images_quad_is_centred_on_the_scaled_pixel() {
        // At 800 x 600 the GUI scale is 1: the 20 pixel current note on (100, 50) is at 90, 40.
        assert_eq!(quad((100, 50), 1.0, CURRENT_NOTE), [90, 40, 20, 20]);
        assert_eq!(quad((100, 50), 1.0, NOTE), [93, 43, 14, 14]);
        assert_eq!(quad((100, 50), 1.0, port::MEMBER), [92, 42, 16, 16]);
        assert_eq!(quad((100, 50), 1.0, port::ARROW), [84, 34, 32, 32]);
        // At scale 1.5 a 14 image is 21 pixels, 10.5 to the left of the pixel (truncated toward zero).
        assert_eq!(quad((100, 50), 1.5, NOTE), [89, 39, 21, 21]);
        // A pixel scaled by the ratio first: (300, 100) x (1.6, 1.2) = (480, 120).
        assert_eq!(scaled((300, 100), (1.6, 1.2)), (480, 120));
    }

    #[test]
    fn stepping_goes_round_the_enabled_explored_notes_toward_the_tail_and_the_head() {
        let mut m = map(2, 1, &[u32::MAX]);
        m.scale = [1.0, 1.0];
        let note = |id: u32, enabled: bool| Note { id, position: [10.0 * id as f32, 10.0, 0.0], enabled, text: format!("n{id}").into_bytes() };
        // The list is the notes last added first: object order 0 1 2 3 is list order 3 2 1 0; note 2 is off.
        let mut h = Hider::new(Some(m), vec![note(0, true), note(1, true), note(2, false), note(3, true)], 1);
        // InitializeMapNotes' current: the first enabled in the area's order.
        assert_eq!(h.current(), Some(0));
        // Next is toward the tail: from 0 round to 3, then 1 (2 is off), then 0.
        let seq: Vec<u32> = (0..4).map(|_| h.step(true).map(|n| n.id).unwrap()).collect();
        assert_eq!(seq, [3, 1, 0, 3]);
        // Previous goes the other way: 3 to 0, then 1, then 3 (skipping the one that is off).
        let seq: Vec<u32> = (0..3).map(|_| h.step(false).map(|n| n.id).unwrap()).collect();
        assert_eq!(seq, [0, 1, 3]);
        // No current note: nothing to step from.
        let mut none = Hider::new(None, vec![note(0, true)], 1);
        assert!(none.step(true).is_none());
    }

    /// The ported constructor and Draw in the viewer's GUI memory (the install's fonts and textures): the label's
    /// viewport, the hider's, the current note's button (its `whitetarget` fill in the orange the
    /// constructor gives it, at the 20-wide quad), the second member's circle in the amber, the arrow in a
    /// viewport of its own over the leader's 32-wide quad, turned by the yaw; nothing for the note that is off.
    #[test]
    fn the_object_draws_the_notes_the_party_and_the_arrow() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 800, 600).expect("the GUI's world");
        let object = new_object(&mut w).unwrap();
        panel_added(&mut w, object, true).unwrap();
        assert_eq!(w.rext(object + 4).unwrap().words(), [0, 0, 588, 294]);
        let mut m = map(2, 1, &[u32::MAX]);
        m.north_axis = 0;
        m.scale = [1.0, 1.0];
        m.offset = [0.0, 0.0];
        m.members = [(300, 100), (200, 50), (-1, -1)];
        m.facing = [90.0, 0.0, 0.0];
        let notes = vec![
            Note { id: 1, position: [100.0, 100.0, 0.0], enabled: false, text: b"off".to_vec() },
            Note { id: 2, position: [150.0, 120.0, 0.0], enabled: true, text: b"on".to_vec() },
        ];
        let h = Hider::new(Some(m), notes, 3);
        assert_eq!(h.current(), Some(1));
        let d = draw_object(&mut w, object, None, &h, (10, 20, 588, 294)).unwrap();
        let images: Vec<(String, [i32; 4], [f32; 3], f32)> = d
            .iter()
            .filter_map(|d| match d {
                Draw::Image { name, x, y, w, h, color, angle, .. } => Some((String::from_utf8_lossy(name).into_owned(), [*x, *y, *w, *h], *color, *angle)),
                _ => None,
            })
            .collect();
        let names: Vec<&str> = images.iter().map(|i| i.0.as_str()).collect();
        assert_eq!(names, ["whitetarget", "lbl_mapcircle", "mm_barrow"], "{d:?}");
        assert_eq!((images[0].1, images[0].2), ([140, 110, 20, 20], tsl_render::gui_colours::ORANGE));
        assert_eq!((images[1].1, images[1].2), ([192, 42, 16, 16], tsl_render::gui_colours::AMBER));
        assert_eq!(images[2].3, 90.0);
        let viewports: Vec<[i32; 4]> = d.iter().filter_map(|d| if let Draw::Viewport { x, y, w, h, .. } = d { Some([*x, *y, *w, *h]) } else { None }).collect();
        assert_eq!(viewports, [[10, 20, 588, 294], [0, 0, 588, 294], [284, 84, 32, 32]]);
        assert_eq!(d.iter().filter(|d| matches!(d, Draw::CloseViewport)).count(), 3);
    }

    fn three_notes() -> Hider {
        let mut m = map(2, 1, &[u32::MAX]);
        m.north_axis = 0;
        m.scale = [1.0, 1.0];
        m.offset = [0.0, 0.0];
        let note = |id: u32, x: f32, y: f32| Note { id, position: [x, y, 0.0], enabled: true, text: format!("n{id}").into_bytes() };
        Hider::new(Some(m), vec![note(1, 100.0, 100.0), note(2, 150.0, 120.0), note(3, 110.0, 102.0)], 1)
    }

    /// HitCheckMouse : the point must be in the hider's extent (edges in), the current note's own button
    /// is asked first, then the pool in Draw's order (the last added note first), each a rectangle with both ends in.
    #[test]
    fn the_mouse_finds_the_current_button_first_then_the_pool_in_draw_order() {
        let h = three_notes();
        assert_eq!(h.current(), Some(0));
        let r = ratios((800, 600));
        let b = h.buttons(r, 1.0);
        assert_eq!(b.iter().map(|b| (b.note, b.rect, b.pool)).collect::<Vec<_>>(), [(0, [90, 90, 20, 20], None), (2, [103, 95, 14, 14], Some(0)), (1, [143, 113, 14, 14], Some(1))]);
        let ext = [10, 20, 588, 294];
        let at = |x: i32, y: i32| h.hit_check(ext, 10 + x, 20 + y, r, 1.0).map(|b| (b.note, b.pool));
        // Both the current button (90..110) and note 3's (103..117) hold (105, 100): the current is asked first.
        assert_eq!(at(105, 100), Some((0, None)));
        assert_eq!(at(112, 100), Some((2, Some(0))));
        // Edges count in: the pool button 143..157 by 113..127.
        assert_eq!(at(157, 127), Some((1, Some(1))));
        assert_eq!(at(158, 127), None);
        assert_eq!(at(143, 112), None);
        // Outside the hider's extent nothing is asked, even over a button.
        assert_eq!(h.hit_check([200, 20, 588, 294], 105 + 10, 120, r, 1.0), None);
        // The extent's edge is in.
        assert!(h.hit_check([0, 0, 588, 294], 588, 294, r, 1.0).is_none());
        assert_eq!(h.hit_check([0, 0, 100, 100], 100, 100, r, 1.0).map(|b| b.note), Some(0));
    }

    /// A note that is not enabled, or not explored, has no button, and the GUI scale grows the rectangles.
    #[test]
    fn a_hidden_note_has_no_button_and_the_scale_grows_them() {
        let mut h = three_notes();
        h.notes[1].enabled = false;
        let r = ratios((800, 600));
        assert_eq!(h.buttons(r, 1.0).iter().map(|b| b.note).collect::<Vec<_>>(), [0, 2]);
        assert_eq!(h.buttons(r, 1.5)[1].rect, [99, 91, 21, 21]);
        assert!(Hider::default().buttons(r, 1.0).is_empty());
    }

    /// : the list entry with the object id becomes current; an unknown id leaves it.
    #[test]
    fn a_click_makes_the_notes_id_current() {
        let mut h = three_notes();
        assert!(h.make_current(2));
        assert_eq!(h.current(), Some(1));
        assert!(!h.make_current(99));
        assert_eq!(h.current(), Some(1));
        // Now note 1 is a pool button and note 2 (id 2) the big one.
        let b = h.buttons(ratios((800, 600)), 1.0);
        assert_eq!((b[0].note, b[0].rect, b[0].pool), (1, [140, 110, 20, 20], None));
    }

    fn write_rgba_png(path: &std::path::Path, width: u32, height: u32, top_down_rgba: &[u8]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create png output dir");
        }
        let file = std::fs::File::create(path).expect("create png file");
        let w = std::io::BufWriter::new(file);
        let mut encoder = png::Encoder::new(w, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("write png header");
        writer.write_image_data(top_down_rgba).expect("write png rgba");
    }

    #[test]
    fn round10_207tel_area_map_renders_adjoining_octagon_dueling_ring_area() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 800, 600).expect("the GUI's world");
        let object = new_object(&mut w).unwrap();
        let img = new_image(&mut w).unwrap();
        panel_added(&mut w, object, true).unwrap();
        let res = tsl_render::resources::Resources::new(&game, Some("207tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("207tel res");
        let are = tsl_formats::gff::Gff::parse(&res.read("207tel", "are").unwrap().unwrap()).unwrap();
        let fields = tsl_render::minimap::map_fields(&are.root).expect("207tel map fields");
        let mut m = AreaMap::of(Some(&fields));

        // Verify the entire 2-Chamber Fight Dojo (Secret Bookcase doorway, Chamber 1 Lobby/Gym,
        // East Archway, and Chamber 2 10m UFC Octagon N/S/E/W edges) fits 100% INSIDE `lbl_map207tel`!
        for [wx, wy] in [
            TEL207_DOJO_DOOR_XY,
            TEL207_DOJO_LOBBY_CENTER,
            [24.2, -18.6],
            [33.4, -11.4],
            TEL207_DOJO_ARCH_CENTER,
            TEL207_DOJO_OCT_CENTER,
            [TEL207_DOJO_OCT_CENTER[0], TEL207_DOJO_OCT_CENTER[1] + 4.8],
            [TEL207_DOJO_OCT_CENTER[0], TEL207_DOJO_OCT_CENTER[1] - 4.8],
            [TEL207_DOJO_OCT_CENTER[0] - 4.8, TEL207_DOJO_OCT_CENTER[1]],
            [TEL207_DOJO_OCT_CENTER[0] + 4.8, TEL207_DOJO_OCT_CENTER[1]],
        ] {
            let (ok, px, py) = m.map_pixel(wx, wy);
            assert!(ok && px > 0 && px < 588 && py > 0 && py < 294, "dojo point ({wx},{wy}) must fit inside 588x294 map, got ({ok},{px},{py})");
        }

        // Calling `set_picture` with `lbl_map207tel` composites the 2-Chamber Fight Dojo
        // (Lobby/Gym + East Archway + 10m UFC Octagon) onto the in-memory texture.
        let mut resref = [0u8; 16];
        resref[..13].copy_from_slice(b"lbl_map207tel");
        set_picture(&mut w, img, &resref).unwrap();
        let tex = w.host.texture("lbl_map207tel").expect("composited lbl_map207tel");
        let (tw, th) = (tex.texture.width as usize, tex.texture.height as usize);
        let bottom_up = tex.texture.rgba(0, 0).expect("decode rgba");
        let pixel_at_world = |wx: f32, wy: f32| -> [u8; 4] {
            let (ok, px, py) = m.map_pixel(wx, wy);
            assert!(ok);
            let ix = ((px as usize) * tw / 588).min(tw - 1);
            let iy_top = ((py as usize) * th / 294).min(th - 1);
            let iy_bot = th - 1 - iy_top;
            let idx = (iy_bot * tw + ix) * 4;
            [bottom_up[idx], bottom_up[idx + 1], bottom_up[idx + 2], bottom_up[idx + 3]]
        };
        // Chamber 1 Lobby floor, East Archway floor, Chamber 2 Octagon center floor, Octagon north wall,
        // and Secret Bookcase doorway corridor must all be crisply painted!
        let lob_px = pixel_at_world(TEL207_DOJO_LOBBY_CENTER[0], TEL207_DOJO_LOBBY_CENTER[1]);
        assert!(lob_px[0] >= 65 && lob_px[1] >= 65 && lob_px[2] >= 65, "Chamber 1 Lobby floor must be painted: {lob_px:?}");
        let arch_px = pixel_at_world(TEL207_DOJO_ARCH_CENTER[0], TEL207_DOJO_ARCH_CENTER[1]);
        assert!(arch_px[0] >= 65 && arch_px[1] >= 65, "East Archway floor must be painted: {arch_px:?}");
        let oct_px = pixel_at_world(TEL207_DOJO_OCT_CENTER[0], TEL207_DOJO_OCT_CENTER[1]);
        assert!(oct_px[0] >= 65 && oct_px[1] >= 65 && oct_px[2] >= 65, "Chamber 2 Octagon floor must be painted: {oct_px:?}");
        let wall_px = pixel_at_world(TEL207_DOJO_OCT_CENTER[0], TEL207_DOJO_OCT_CENTER[1] + 5.14);
        assert!(wall_px[0] >= 170 && wall_px[1] >= 170, "Chamber 2 Octagon north wall outline must be crisp bright grey: {wall_px:?}");
        let corr_px = pixel_at_world(TEL207_DOJO_DOOR_XY[0], TEL207_DOJO_DOOR_XY[1] + 0.8);
        assert!(corr_px[0] >= 65 && corr_px[1] >= 65, "Secret Bookcase corridor floor must be painted: {corr_px:?}");

        // Optional visual proof render dump when `PR_W7_MAP_PROOF_DIR` is set.
        if let Ok(dir) = std::env::var("PR_W7_MAP_PROOF_DIR") {
            let row_bytes = tw * 4;
            let top_down: Vec<u8> = bottom_up.chunks_exact(row_bytes).rev().flatten().copied().collect();
            write_rgba_png(&std::path::Path::new(&dir).join("lbl_map207tel_2chamber.png"), tw as u32, th as u32, &top_down);
        }

        // Fog-of-war naturally conceals the Octagon when unexplored, and uncovers it when visited!
        assert!(!m.is_world_point_explored(TEL207_DOJO_OCT_CENTER[0], TEL207_DOJO_OCT_CENTER[1]));
        m.set_world_point_explored(TEL207_DOJO_OCT_CENTER[0], TEL207_DOJO_OCT_CENTER[1], 1);
        assert!(m.is_world_point_explored(TEL207_DOJO_OCT_CENTER[0], TEL207_DOJO_OCT_CENTER[1]));
        m.set_member_location(0, TEL207_DOJO_OCT_CENTER[0], TEL207_DOJO_OCT_CENTER[1]);
        let h = Hider::new(Some(m), Vec::new(), 1);
        let d = draw_object(&mut w, object, Some(img), &h, (10, 20, 588, 294)).unwrap();
        assert!(d.iter().any(|x| matches!(x, Draw::Image { name, .. } if name == b"lbl_map207tel")));
        assert!(d.iter().any(|x| matches!(x, Draw::Image { name, .. } if name == b"mm_barrow")));
    }

    #[test]
    fn m074_procedural_map_renders_two_zones_five_pads_and_cyan_forcefield() {
        assert!(is_in_module_074_area("201tel", 220.0, -140.0));
        assert!(is_in_module_074_area("202TEL", 206.0, -124.5));
        assert!(!is_in_module_074_area("201tel", 66.45, -42.90));
        assert!(!is_in_module_074_area("207tel", 220.0, -140.0));

        let mut map = AreaMap::of(Some(&m074_map_fields()));
        map.explore_all();
        assert!(map.has_map());
        // Verify isotropic 1:1 world scale and that every Zone 1/2 landmark fits inside 588x294.
        assert!((map.scale[0].abs() - map.scale[1].abs()).abs() < 1e-4, "M074 map must be isotropic: {:?}", map.scale);
        for [wx, wy] in [
            [220.0, -152.6],
            [215.6, -143.2],
            [220.0, -141.4],
            [220.0, -136.8],
            [206.0, -124.5],
            [213.0, -124.5],
            [220.0, -124.5],
            [227.0, -124.5],
            [234.0, -124.5],
            [220.0, -116.0],
        ] {
            let (ok, px, py) = map.map_pixel(wx, wy);
            assert!(ok && px > 0 && px < 588 && py > 0 && py < 294, "M074 point ({wx},{wy}) out of bounds: ({ok},{px},{py})");
            assert!(map.is_world_point_explored(wx, wy), "M074 point ({wx},{wy}) must be explored");
        }

        let rgba = render_m074_map_rgba(512, 256);
        assert_eq!(rgba.len(), 512 * 256 * 4);
        let sample = |wx: f32, wy: f32| -> [u8; 4] {
            let (ok, px, py) = map.map_pixel(wx, wy);
            assert!(ok);
            let ix = ((px as usize) * 512 / 588).min(511);
            let iy = ((py as usize) * 256 / 294).min(255);
            let idx = (iy * 512 + ix) * 4;
            [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
        };
        // Zone 1 concourse floor painted, Zone 2 apron floor painted, all 5 ship silhouettes brighter
        // than dark pad surround, glowing cyan forcefield strongly cyan-dominant at Y = -116.0!
        let z1 = sample(220.0, -148.0);
        assert!(z1[0] >= 80 && z1[1] >= 85, "Zone 1 concourse floor must be bright slate: {z1:?}");
        let ff = sample(220.0, -116.0);
        assert!(ff[2] >= 220 && ff[1] >= 200, "North Launch Bay forcefield must glow cyan: {ff:?}");
        for pad_x in [206.0f32, 213.0, 220.0, 227.0, 234.0] {
            let ship = sample(pad_x, -124.5);
            assert!(ship[0].max(ship[1]).max(ship[2]) >= 95, "Ship silhouette on pad {pad_x} must stand out: {ship:?}");
        }
        let wall_w = sample(201.82, -126.0);
        assert!(wall_w[0] >= 180 && wall_w[1] >= 180, "Apron west wall must have crisp KOTOR white stroke: {wall_w:?}");

        if let Ok(dir) = std::env::var("PR_W7_MAP_PROOF_DIR") {
            write_rgba_png(&std::path::Path::new(&dir).join("lbl_map_m074.png"), 512, 256, &rgba);
        }

        // Verify `set_picture` registers `lbl_map_m074` in ResHost without modifying disk.
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 800, 600).expect("the GUI's world");
        let img = new_image(&mut w).unwrap();
        let mut resref = [0u8; 16];
        resref[..M074_MAP_TEXTURE.len()].copy_from_slice(M074_MAP_TEXTURE.as_bytes());
        set_picture(&mut w, img, &resref).unwrap();
        assert!(w.host.texture_exists(M074_MAP_TEXTURE));
    }
}

#[cfg(test)]
mod image_tests {
}
