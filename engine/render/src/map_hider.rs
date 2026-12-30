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

/// Vanilla KOTOR II-authentic bright green area transition doorway bar colour for dynamic map
/// overlays (e.g. `207tel`'s Telos Dueling Ring doorway `pr_tel_ring_en` / `pr_tel_ring_ex`).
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
/// retail `lbl_map<module>.tpc` textures (such as `207tel`'s Telos Dueling Ring entrance & exit).
/// Uses live area placeable coordinates when available and suppresses in Classic Vanilla mode.
pub fn area_transitions_for_module(area: &str, live_server: Option<&tsl_sim::server::Server>) -> Vec<MapTransition> {
    if !area.eq_ignore_ascii_case("207tel") || tsl_sim::server::is_classic_vanilla_only() {
        return Vec::new();
    }
    let find_placeable_xy = |tag: &[u8]| -> Option<[f32; 2]> {
        let a = live_server?.area.as_ref()?;
        for &oid in &a.list {
            if let Some(tsl_sim::Thing::Placeable(p)) = a.get(oid)
                && p.object.tag.eq_ignore_ascii_case(tag)
            {
                let pos = p.object.position();
                return Some([pos[0], pos[1]]);
            }
        }
        None
    };
    let entry = find_placeable_xy(tsl_sim::phase_a::TAG_TEL_RING_ENTRY)
        .unwrap_or([tsl_sim::phase_a::TEL_RING_ENTRY_DOOR[0], tsl_sim::phase_a::TEL_RING_ENTRY_DOOR[1]]);
    let exit = find_placeable_xy(tsl_sim::phase_a::TAG_TEL_RING_EXIT)
        .unwrap_or([tsl_sim::phase_a::TEL_RING_EXIT_DOOR[0], tsl_sim::phase_a::TEL_RING_EXIT_DOOR[1]]);
    vec![
        // Swoop Lounge north-wall Dueling Ring doorway (`pr_tel_ring_en`), aligned flush along
        // the north wall without protruding past the east wall corner.
        MapTransition {
            a: [entry[0] - 1.40, entry[1] + 0.15],
            b: [entry[0] + 1.05, entry[1] + 0.15],
            thickness_map588: 5.0,
        },
        // South exit doorway inside the Octagonal Cage Match (`pr_tel_ring_ex`).
        MapTransition {
            a: [exit[0] - 1.33, exit[1]],
            b: [exit[0] + 1.33, exit[1]],
            thickness_map588: 5.0,
        },
    ]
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

    #[test]
    fn round10_207tel_area_map_draws_green_dueling_ring_transition_line() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 800, 600).expect("the GUI's world");
        let object = new_object(&mut w).unwrap();
        panel_added(&mut w, object, true).unwrap();
        let res = tsl_render::resources::Resources::new(&game, Some("207tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("207tel res");
        let are = tsl_formats::gff::Gff::parse(&res.read("207tel", "are").unwrap().unwrap()).unwrap();
        let fields = tsl_render::minimap::map_fields(&are.root).expect("207tel map fields");
        let mut m = AreaMap::of(Some(&fields));
        m.explore_all();
        m.set_member_location(0, 28.5, -22.3);
        let mut h = Hider::new(Some(m.clone()), Vec::new(), 1);
        h.transitions = area_transitions_for_module("207tel", None);
        assert_eq!(h.transitions.len(), 2, "207tel must expose entry & exit green transition bars");
        assert!(area_transitions_for_module("201tel", None).is_empty(), "non-207tel must have no Dueling Ring bars");

        let d = draw_object(&mut w, object, None, &h, (10, 20, 588, 294)).unwrap();
        let greens: Vec<[i32; 4]> = d
            .iter()
            .filter_map(|draw| match draw {
                Draw::Viewport { x, y, w, h, color, .. } if *color == TRANSITION_LINE_GREEN => Some([*x, *y, *w, *h]),
                _ => None,
            })
            .collect();
        assert_eq!(greens.len(), 2, "Area Map must draw both green Dueling Ring bars: {d:?}");
        // Entry door bar sits right at pr_tel_ring_en (map588 ~(424, 117))!
        let (ok, ex, ey) = m.map_pixel(tsl_sim::phase_a::TEL_RING_ENTRY_DOOR[0], tsl_sim::phase_a::TEL_RING_ENTRY_DOOR[1]);
        assert!(ok);
        let entry_bar = greens[0];
        assert!(entry_bar[0] <= ex && ex <= entry_bar[0] + entry_bar[2], "entry bar {entry_bar:?} must span x={ex}");
        assert!((entry_bar[1] + entry_bar[3] / 2 - ey).abs() <= 4, "entry bar {entry_bar:?} must align with y={ey}");
        assert!(entry_bar[2] >= 12 && entry_bar[3] >= 3, "entry bar must be clearly legible: {entry_bar:?}");
        // Must be drawn BEFORE the hider viewport ([0, 0, 588, 294]) so fog-of-war naturally masks unexplored areas!
        let first_green = d.iter().position(|x| matches!(x, Draw::Viewport { color, .. } if *color == TRANSITION_LINE_GREEN)).unwrap();
        let hider_vp = d.iter().position(|x| matches!(x, Draw::Viewport { x: 0, y: 0, w: 588, h: 294, .. })).unwrap();
        assert!(first_green < hider_vp, "green transition bars must draw under fog-of-war/icons");
    }
}

#[cfg(test)]
mod image_tests {
    use super::*;


}
