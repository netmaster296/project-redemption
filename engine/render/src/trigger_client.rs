//! CSWCTrigger, the client's trigger: a trigger's outline as the client keeps
//! it, its highlight, its animation and the area-transition prompt's point on it, without a window.
//!
//! From the engine:
//! - AIUpdate: the clock of the placeable's, except that the fade countdown loses the
//! milliseconds of the update *before* (the new ones are stored after it). A trigger not flagged
//! for deletion runs UpdatePosition, the virtual at 0x18, UpdateAreaTransitionDisplay
//! and AnimationUpdate; one that is flagged counts down by the milliseconds and, when they
//! are as many or more, is deleted from the game object array
//! - GetCenter: the box's centre as `(min + max) * 0.5`, projected by the module
//! camera onto the GUI, and 1
//! when the centre is in front of the camera, 2 behind (`crate::pick::project`)
//! - : a small number mapped to 0..4 (the trigger kinds' shapes)
//! - : the first side of the outline the player's line of sight crosses (the
//! sim's `segments_meet`, checked by walkmesh-reference)
//! - UpdateAreaTransitionDisplay: where the area transition prompt sits (below).
//!
//! The model's AurPartTrigger calls (the highlight volume), the render list and the GUI's
//! GetAreaTranstionPosition are the scene's and the GUI's; they are the `Highlight` and the
//! returned point here.

use crate::client_anim::AnimBase;
use crate::object_anim::{Kind, ObjectAnim, Table};
use glam::Vec3;
use tsl_formats::twoda::TwoDA;

/// CSWCAnimBaseTrigger::ServerToClientAnimation.
pub fn server_to_client(id: u16) -> u16 {
    match id {
        0x279f => 0x15b,
        0x27a0 => 0x15e,
        _ => id,
    }
}

pub fn shape_of(n: i32) -> i32 {
    match n {
        0 | 3 | 6 | 9 | 0xe => 0,
        1 | 4 | 7 | 10 | 0xf => 1,
        0x11 | 0x13 | 0x15 | 0x17 | 0x19 => 2,
        2 | 5 | 8 | 0xb | 0x10 => 3,
        0x12 | 0x14 | 0x16 | 0x18 | 0x1a => 4,
        _ => -1,
    }
}

/// What AurPartTriggerSetHighlightParams and AurPartTriggerSetHighlight are
/// told: the colour, the extra (the third argument), and the fourth and fifth (0 here), then the
/// highlight on with the trigger's value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Highlight {
    pub color: [f32; 3],
    pub extra: f32,
    pub on_value: f32,
}

const CYAN_RED: f32 = f32::from_bits(0x3e99_999a);
const QUARTER: f32 = f32::from_bits(0x3e80_0000);
const TRAP_EXTRA: f32 = f32::from_bits(0x3eb3_3333);

/// The client trigger.
#[derive(Clone, Debug)]
pub struct TriggerClient {
    pub anim: ObjectAnim,
    pub fade_ms: u32,
    pub corners: Vec<[f32; 3]>,
    /// ..: where UpdatePosition puts it.
    pub position: [f32; 3],
    /// : a trigger of this kind has no highlight.
    pub no_highlight: bool,
    /// : an area transition (blue); else a trap or the like (the cyan one).
    pub transition: bool,
    /// : displayed (the mouse is over it).
    pub displayed: bool,
    pub flag_114: bool,
    /// : the value AurPartTriggerSetHighlight gets.
    pub highlight_value: f32,
    /// : the render list's handle (None: not in the list).
    pub in_render_list: bool,
    pub deleting: bool,
    pub delete_ms: u32,
    pub cursor: u16,
    /// : the trigger has its area (the line-of-sight checks need it).
    pub has_area: bool,
}

impl TriggerClient {
    /// CSWCTrigger::CSWCTrigger: nothing shown, no outline, cursor field untouched.
    pub fn new(corners: Vec<[f32; 3]>) -> TriggerClient {
        TriggerClient {
            anim: ObjectAnim::new(Kind::Trigger, 0, server_to_client),
            fade_ms: 0,
            corners,
            position: [0.0; 3],
            no_highlight: false,
            transition: false,
            displayed: false,
            flag_114: false,
            highlight_value: 0.0,
            in_render_list: false,
            deleting: false,
            delete_ms: 0,
            cursor: 0,
            has_area: true,
        }
    }

    /// What AIUpdate does with `dt_ms` after the countdowns.
    pub fn ai_update(&mut self, dt_ms: u32) -> AiStep {
        // The fade countdown loses the milliseconds of the update before: is stored later.
        let before = self.anim.dt_ms;
        if self.fade_ms != 0 {
            self.fade_ms = self.fade_ms.saturating_sub(before);
        }
        self.anim.dt_ms = dt_ms;
        if !self.deleting {
            return AiStep::Update;
        }
        if dt_ms < self.delete_ms {
            self.delete_ms -= dt_ms;
            AiStep::Wait
        } else {
            AiStep::Delete
        }
    }

    /// UpdatePosition: `min + (max - min) * 0.5` of the outline's box (corner 0 alone
    /// when it has one corner; an outline without corners reads the pointer: left alone here).
    pub fn update_position(&mut self) {
        let Some((min, max)) = self.bounds() else { return };
        let half = |lo: f32, hi: f32| lo + (hi - lo) * 0.5;
        self.position = [half(min[0], max[0]), half(min[1], max[1]), half(min[2], max[2])];
    }

    /// The box of the corners (min, max).
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let first = *self.corners.first()?;
        let (mut min, mut max) = (first, first);
        for c in &self.corners[1..] {
            for k in 0..3 {
                if c[k] < min[k] {
                    min[k] = c[k];
                }
                if max[k] < c[k] {
                    max[k] = c[k];
                }
            }
        }
        Some((min, max))
    }

    /// GetCenter: the box's centre as `(min + max) * 0.5` (starting from f32::MAX and
    /// -f32::MAX, so an outline without corners gives nothing), projected for `camera` on a GUI of
    /// `gui` pixels. Returns the GUI position and 1 in front, 2 behind.
    pub fn get_center(&self, camera: &crate::camera::Camera, gui: (u32, u32)) -> Option<([f32; 2], u8)> {
        let (min, max) = self.bounds()?;
        let c = Vec3::new((min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5, (min[2] + max[2]) * 0.5);
        let (p, side) = crate::pick::project(camera, gui, c);
        Some(([p.x, p.y], side))
    }

    /// The highlight sets (called after the trigger joined the render list). None for
    /// a trigger that has no highlight.
    pub fn highlight(&self) -> Option<Highlight> {
        if self.no_highlight {
            return None;
        }
        let extra = if self.displayed { QUARTER } else { 0.0 };
        let color = if self.transition { [0.0, 0.0, 1.0] } else { [CYAN_RED, 1.0, 1.0] };
        Some(Highlight { color, extra, on_value: self.highlight_value })
    }

    /// DisplayTrigger: the mouse over it or off it; the highlight to apply when it
    /// changed (the same colours with the new extra).
    pub fn display(&mut self, on: bool) -> Option<Highlight> {
        if on == self.displayed {
            return None;
        }
        self.displayed = on;
        self.highlight()
    }

    /// SpecialDisplayTrigger: a trigger without a highlight
    /// joins the render list in the mode of its kind (1 a trap, 2 a transition) and gets the
    /// colour of its kind, yellow or blue, the extra 0.35 or 0.25, and 0 where it is neither
    /// lit nor displayed. None when the trigger has no highlight.
    pub fn special_display(&mut self, lit: bool) -> Option<(Highlight, u32)> {
        if self.no_highlight {
            return None;
        }
        let (color, mut extra, mode) = if self.transition { ([0.0, 0.0, 1.0], QUARTER, 2) } else { ([1.0, 1.0, 0.0], TRAP_EXTRA, 1) };
        self.in_render_list = true;
        if !lit && !self.displayed {
            extra = 0.0;
        }
        Some((Highlight { color, extra, on_value: self.highlight_value }, mode))
    }

    /// SetCursor: cursors.2da's CursorID of the row, when the cell reads.
    pub fn set_cursor(&mut self, row: u8, cursors: &TwoDA) {
        if let Some(v) = cursors.get(row as usize, "CursorID").and_then(|v| v.trim().parse::<i32>().ok()) {
            self.cursor = v as u16;
        }
    }

    /// CSWCTrigger::AnimationUpdate. A fire-and-forget animation that runs out flags
    /// the trigger for deletion in 500 ms (the same 500 for the animation 0x15c and the others)
    /// and its time left becomes 0; otherwise a looping animation showing lets the first queued
    /// play (flag 1).
    pub fn animation_update<B: AnimBase>(&mut self, base: &mut B, t: &Table) {
        if self.deleting {
            return;
        }
        if self.anim.showing_fire_and_forget(t) {
            self.anim.remaining = self.anim.remaining.wrapping_sub(self.anim.dt_ms as i32);
            if self.anim.remaining < 0 {
                self.deleting = true;
                self.delete_ms = 500;
                self.anim.remaining = 0;
                return;
            }
        }
        if (self.anim.current == 0 || t.looping(self.anim.current, self.anim.map))
            && let Some((id, speed, time)) = self.anim.top()
        {
            self.anim.current = id;
            base.play(id, speed, 1, 0.0);
            self.anim.remaining = time as i32;
            self.anim.remove_top();
        }
    }

    /// : the first side of the outline (a side runs from corner `i` to the next, the
    /// last to the first) that the segment `from` to `to` meets, and where. Needs the trigger's area.
    pub fn first_side_met(&self, from: [f32; 2], to: [f32; 2]) -> Option<[f32; 2]> {
        if !self.has_area {
            return None;
        }
        let n = self.corners.len();
        for i in 0..n {
            let next = if i == n - 1 { 0 } else { i + 1 };
            let (a, b) = (self.corners[i], self.corners[next]);
            let (met, at) = tsl_sim::subarea::segments_meet(from, to, [a[0], a[1]], [b[0], b[1]]);
            if met {
                return at;
            }
        }
        None
    }
}

/// What AIUpdate asks for this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiStep {
    /// UpdatePosition, UpdateAreaTransitionDisplay, AnimationUpdate.
    Update,
    /// Flagged for deletion, counting down.
    Wait,
    /// Delete the object.
    Delete,
}

/// The player as UpdateAreaTransitionDisplay reads it.
#[derive(Clone, Copy, Debug)]
pub struct Walker {
    /// : the position.
    pub position: [f32; 3],
    pub facing: [f32; 3],
    /// The module camera's y direction (x, y) when the GUI's is set; flattened and normalised.
    pub camera_facing: Option<[f32; 2]>,
    /// The player's Gob node 0xfe position z (the head), None without a Gob.
    pub head_z: Option<f32>,
}

/// The area checks of the prompt's line: the area's direct-line test at virtual method (nonzero:
/// blocked) and the server area's NoNonWalkPolys (zero: not walkable all along). `None` for the
/// second when the client area has no server area.
pub trait TransitionArea {
    fn blocked(&mut self, from: [f32; 3], to: [f32; 3]) -> bool;
    fn walkable(&mut self, from: [f32; 3], to: [f32; 3], z: f32) -> Option<bool>;
}

/// UpdateAreaTransitionDisplay's sight line length (the facing times 8).
pub const SIGHT: f32 = 8.0;

/// The facing the prompt looks along: the camera's y direction flattened and
/// normalised when the GUI asks for the camera, else the player's own vector.
pub fn sight_direction(w: &Walker) -> [f32; 3] {
    match w.camera_facing {
        Some([x, y]) => {
            let len = ((x * x + y * y) as f64).sqrt() as f32;
            if len == 0.0 { [0.0, 0.0, 0.0] } else { [x / len, y / len, 0.0] }
        }
        None => w.facing,
    }
}

impl TriggerClient {
    /// UpdateAreaTransitionDisplay for a transition trigger: where the prompt goes.
    /// `offered` is the object position of the transition now on offer (the in-game GUI's
    /// None is the id 0x7f000000: nothing on offer). Returns the point the prompt takes
    /// (CGuiInGame::GetAreaTranstionPosition is called with the trigger's id and it).
    pub fn transition_point(&self, w: &Walker, offered: Option<[f32; 3]>, area: &mut impl TransitionArea) -> Option<[f32; 3]> {
        if !self.transition {
            return None;
        }
        let dir = sight_direction(w);
        let from = [w.position[0], w.position[1]];
        let to = [w.position[0] + dir[0] * SIGHT, w.position[1] + dir[1] * SIGHT];
        let at = self.first_side_met(from, to)?;
        let head = w.head_z.unwrap_or(w.position[2] + 1.0);
        let mut visible = true;
        if self.has_area {
            let start = [w.position[0], w.position[1], head];
            let end = [at[0], at[1], head];
            if area.blocked(start, end) || area.walkable(start, end, head) == Some(false) {
                visible = false;
            }
        }
        if !visible {
            return None;
        }
        // The point offered is at the head's height.
        let point = [at[0], at[1], head];
        // The new point and the player are both at the head's height by now
        // so only x and y count; the offered object's distance is taken from the player's own position.
        let own = (at[0] - w.position[0]).powi(2) + (at[1] - w.position[1]).powi(2);
        match offered {
            None => Some(point),
            Some(o) => {
                let theirs = (o[0] - w.position[0]).powi(2) + (o[1] - w.position[1]).powi(2) + (o[2] - w.position[2]).powi(2);
                (own < theirs).then_some(point)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Base {
        played: Vec<(u16, f32, u32)>,
    }
    impl AnimBase for Base {
        fn has(&self, _id: u16) -> bool {
            true
        }
        fn length_ms(&self, _id: u16) -> f32 {
            600.0
        }
        fn time_ms(&self, _id: u16) -> f32 {
            0.0
        }
        fn play(&mut self, id: u16, speed: f32, flags: u32, _start: f32) {
            self.played.push((id, speed, flags));
        }
        fn overlay(&mut self, _id: u16, _speed: f32, _flags: u32) {}
    }

    fn square() -> Vec<[f32; 3]> {
        vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 2.0, 1.0], [0.0, 2.0, 1.0]]
    }

    fn rows() -> Table {
        let mut t = TwoDA::new(["name", "looping", "fireforget", "stationary"].map(String::from).to_vec());
        for row in 0..0x200u32 {
            let (looping, ff) = match row {
                0 => (1, 0),
                0x15c | 0x15b => (0, 1),
                _ => (0, 0),
            };
            t.push_row(row.to_string(), vec!["x".into(), looping.to_string(), ff.to_string(), "1".into()]);
        }
        Table::new(&t)
    }

    #[test]
    fn the_anim_base_numbers_and_shapes() {
        assert_eq!(server_to_client(0x279f), 0x15b);
        assert_eq!(server_to_client(0x27a0), 0x15e);
        assert_eq!(server_to_client(0x27a1), 0x27a1);
        let want: [(i32, i32); 8] = [(0, 0), (0xe, 0), (1, 1), (0xf, 1), (0x11, 2), (2, 3), (0x1a, 4), (0x1b, -1)];
        for (n, s) in want {
            assert_eq!(shape_of(n), s, "{n:#x}");
        }
        assert_eq!(shape_of(-1), -1);
        assert_eq!(shape_of(0xc), -1);
    }

    #[test]
    fn position_and_box_of_the_outline() {
        let mut t = TriggerClient::new(square());
        t.update_position();
        assert_eq!(t.position, [2.0, 1.0, 0.5]);
        assert_eq!(t.bounds(), Some(([0.0, 0.0, 0.0], [4.0, 2.0, 1.0])));
        let mut none = TriggerClient::new(vec![]);
        none.update_position();
        assert_eq!(none.position, [0.0; 3]);
        // One corner: the box is the corner.
        let mut one = TriggerClient::new(vec![[3.0, 4.0, 5.0]]);
        one.update_position();
        assert_eq!(one.position, [3.0, 4.0, 5.0]);
    }

    #[test]
    fn the_highlight_colours_and_extras_are_expected() {
        let mut t = TriggerClient::new(square());
        t.highlight_value = 0.75;
        // A trap trigger: (0.3, 1, 1), extra 0 until the mouse is over it, then 0.25.
        let h = t.highlight().unwrap();
        assert_eq!((h.color, h.extra, h.on_value), ([0.3, 1.0, 1.0], 0.0, 0.75));
        assert_eq!(CYAN_RED.to_bits(), 0x3e99999a);
        assert_eq!(t.display(true).unwrap().extra, 0.25);
        assert_eq!(t.display(true), None, "no change");
        assert_eq!(t.display(false).unwrap().extra, 0.0);
        t.transition = true;
        assert_eq!(t.highlight().unwrap().color, [0.0, 0.0, 1.0]);
        // No highlight for the kind, whatever the mouse does.
        t.no_highlight = true;
        assert_eq!(t.highlight(), None);
        assert_eq!(t.display(true), None);
        // SpecialDisplayTrigger: yellow/0.35 for a trap, blue/0.25 for a transition, extra 0 when neither lit nor displayed.
        let mut t = TriggerClient::new(square());
        let (h, mode) = t.special_display(true).unwrap();
        assert_eq!((h.color, mode), ([1.0, 1.0, 0.0], 1));
        assert_eq!(h.extra.to_bits(), 0x3eb33333);
        assert!(t.in_render_list);
        assert_eq!(t.special_display(false).unwrap().0.extra, 0.0);
        t.displayed = true;
        assert_eq!(t.special_display(false).unwrap().0.extra.to_bits(), 0x3eb33333);
        t.transition = true;
        let (h, mode) = t.special_display(true).unwrap();
        assert_eq!((h.color, h.extra, mode), ([0.0, 0.0, 1.0], 0.25, 2));
    }

    #[test]
    fn the_fade_countdown_loses_the_updates_before() {
        let mut t = TriggerClient::new(square());
        t.fade_ms = 100;
        // The first update: is still 0, so the countdown does not move; then it stores 30.
        assert_eq!(t.ai_update(30), AiStep::Update);
        assert_eq!(t.fade_ms, 100);
        assert_eq!(t.ai_update(30), AiStep::Update);
        assert_eq!(t.fade_ms, 70, "the second update takes the first's 30");
        // Flagged for deletion: counts down, deleted when the milliseconds are as many.
        t.deleting = true;
        t.delete_ms = 50;
        assert_eq!(t.ai_update(30), AiStep::Wait);
        assert_eq!(t.delete_ms, 20);
        assert_eq!(t.ai_update(20), AiStep::Delete);
    }

    #[test]
    fn a_finished_animation_flags_the_trigger_for_deletion_in_half_a_second() {
        let t = rows();
        let mut base = Base { played: vec![] };
        let mut c = TriggerClient::new(square());
        c.anim.current = 0;
        c.anim.looping = 0;
        c.anim.add_fire_forget(0x15c, &mut base);
        assert_eq!((c.anim.queue[0].time, c.anim.queue[0].speed), (600, 1.0));
        c.anim.dt_ms = 16;
        c.animation_update(&mut base, &t);
        assert_eq!(base.played, vec![(0x15c, 1.0, 1)]);
        assert_eq!(c.anim.remaining, 600);
        for _ in 0..40 {
            c.anim.dt_ms = 16;
            c.animation_update(&mut base, &t);
        }
        assert!(c.deleting);
        assert_eq!(c.delete_ms, 500);
        assert_eq!(c.anim.remaining, 0);
    }

    #[test]
    fn the_cursor_comes_from_cursors_2da() {
        let mut cursors = TwoDA::new(["label", "CursorID"].map(String::from).to_vec());
        cursors.push_row("0", vec!["a".into(), "12".into()]);
        cursors.push_row("1", vec!["b".into(), "".into()]);
        let mut t = TriggerClient::new(square());
        t.set_cursor(0, &cursors);
        assert_eq!(t.cursor, 12);
        t.set_cursor(1, &cursors);
        assert_eq!(t.cursor, 12, "an empty cell leaves it");
        t.set_cursor(7, &cursors);
        assert_eq!(t.cursor, 12);
    }

    struct Open;
    impl TransitionArea for Open {
        fn blocked(&mut self, _f: [f32; 3], _t: [f32; 3]) -> bool {
            false
        }
        fn walkable(&mut self, _f: [f32; 3], _t: [f32; 3], _z: f32) -> Option<bool> {
            Some(true)
        }
    }
    struct Wall;
    impl TransitionArea for Wall {
        fn blocked(&mut self, _f: [f32; 3], _t: [f32; 3]) -> bool {
            true
        }
        fn walkable(&mut self, _f: [f32; 3], _t: [f32; 3], _z: f32) -> Option<bool> {
            Some(true)
        }
    }
    struct Hole;
    impl TransitionArea for Hole {
        fn blocked(&mut self, _f: [f32; 3], _t: [f32; 3]) -> bool {
            false
        }
        fn walkable(&mut self, _f: [f32; 3], _t: [f32; 3], _z: f32) -> Option<bool> {
            Some(false)
        }
    }

    fn walker() -> Walker {
        Walker { position: [-3.0, 1.0, 0.0], facing: [1.0, 0.0, 0.0], camera_facing: None, head_z: None }
    }

    #[test]
    fn the_prompt_takes_the_side_the_player_faces_when_nothing_blocks_it() {
        let mut t = TriggerClient::new(square());
        t.transition = true;
        // Facing +x from x = -3: the 8 m line crosses two sides, x = 0 (corner 3 to 0, the last side)
        // and x = 4 (corner 1 to 2). takes the first in the outline's order, not the
        // nearest: x = 4.
        let p = t.first_side_met([-3.0, 1.0], [5.0, 1.0]).unwrap();
        assert_eq!(p, [4.0, 1.0]);
        assert_eq!(t.transition_point(&walker(), None, &mut Open), Some([4.0, 1.0, 1.0]), "at the head's height (z + 1 without a head)");
        // The line of sight blocked, or the floor not walkable along it: no prompt.
        assert_eq!(t.transition_point(&walker(), None, &mut Wall), None);
        assert_eq!(t.transition_point(&walker(), None, &mut Hole), None);
        // A trigger that is not a transition makes none.
        t.transition = false;
        assert_eq!(t.transition_point(&walker(), None, &mut Open), None);
        // Facing away: the line meets no side.
        t.transition = true;
        let mut away = walker();
        away.facing = [-1.0, 0.0, 0.0];
        assert_eq!(t.transition_point(&away, None, &mut Open), None);
    }

    #[test]
    fn the_nearer_transition_keeps_the_prompt() {
        let mut t = TriggerClient::new(square());
        t.transition = true;
        // The point is 7 m away; one on offer at 2 m stays, one at 23 m is replaced.
        assert_eq!(t.transition_point(&walker(), Some([-1.0, 1.0, 0.0]), &mut Open), None);
        assert_eq!(t.transition_point(&walker(), Some([20.0, 1.0, 0.0]), &mut Open), Some([4.0, 1.0, 1.0]));
        // Equal distances: not nearer, kept. The offered one's height counts (the player is at z 0).
        assert_eq!(t.transition_point(&walker(), Some([4.0, 1.0, 0.0]), &mut Open), None);
        assert_eq!(t.transition_point(&walker(), Some([4.0, 1.0, 1.0]), &mut Open), Some([4.0, 1.0, 1.0]));
    }

    #[test]
    fn the_camera_direction_is_flattened_and_normalised() {
        let mut w = walker();
        w.camera_facing = Some([0.0, 2.0]);
        assert_eq!(sight_direction(&w), [0.0, 1.0, 0.0]);
        w.camera_facing = Some([0.0, 0.0]);
        assert_eq!(sight_direction(&w), [0.0, 0.0, 0.0]);
        w.camera_facing = None;
        assert_eq!(sight_direction(&w), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn a_trigger_with_non_looping_row_zero_still_pops_blast_animation() {
        // In real animations.2da, row 0 ("walk") has Looping = 0; newly created traps start at
        // anim.current = 0 and must still pop queued 0x15c ("activate") blasts (R2-50).
        let mut t = TwoDA::new(["label", "name", "looping", "fireforget"].map(String::from).to_vec());
        for i in 0..=0x15c {
            let (name, looping, ff) = match i {
                0 => ("walk", "0", "0"),
                0x15c => ("activate", "0", "1"),
                _ => ("", "0", "0"),
            };
            t.push_row(&i.to_string(), vec![i.to_string(), name.into(), looping.into(), ff.into()]);
        }
        let table = Table::new(&t);
        let mut base = Base { played: vec![] };
        let mut c = TriggerClient::new(square());
        c.anim.add_fire_forget(0x15c, &mut base);
        c.anim.dt_ms = 16;
        c.animation_update(&mut base, &table);
        assert_eq!(base.played, vec![(0x15c, 1.0, 1)]);
        assert_eq!(c.anim.current, 0x15c);
    }
}
