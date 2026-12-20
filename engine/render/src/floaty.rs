use tsl_gui::fpu::ftol;

use crate::combat_fx::dot;

/// The note's colours (the static initializers' vectors).
pub mod color {
    pub const DAMAGE: [u32; 3] = [0x3f3d_70a4, 0x3de1_47ae, 0];
    pub const HEAL: [u32; 3] = [0x3e8f_5c29, 0x3f6b_851f, 0x3de1_47ae];
    pub const WHITE: [u32; 3] = [0x3f80_0000; 3];
    pub const KIND_3: [u32; 3] = [0x3f73_3333, 0, 0x3f59_999a];
    pub const KIND_4: [u32; 3] = [0x3f7a_e148, 0x3ee6_6666, 0];
}

pub const SHORT: f32 = 1.5;
pub const LONG: f32 = 3.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub object: u32,
    pub text: Vec<u8>,
    pub color: [f32; 3],
    pub duration: f32,
}

/// What asks outside itself.
pub trait NoteHost {
    fn floating_numbers(&mut self) -> Option<bool>;
    /// `CClientExoAppInternal::GetGUIString`.
    fn gui_string(&mut self, number: u32) -> Vec<u8>;
    fn add(&mut self, note: Note);
}

fn colour(bits: [u32; 3]) -> [f32; 3] {
    bits.map(f32::from_bits)
}

pub fn note<H: NoteHost + ?Sized>(host: &mut H, object: u32, kind: u8, value: i32) {
    if host.floating_numbers() == Some(false) {
        return;
    }
    let (text, bits, duration) = match kind {
        0 => (value.to_string().into_bytes(), color::DAMAGE, SHORT),
        1 => (value.to_string().into_bytes(), color::HEAL, SHORT),
        2 => (host.gui_string(0x55d), color::WHITE, SHORT),
        3 | 4 => {
            let mut text = host.gui_string(if kind == 3 { 0x9697 } else { 0x7d9a });
            text.push(b' ');
            text.extend(value.to_string().into_bytes());
            (text, if kind == 3 { color::KIND_3 } else { color::KIND_4 }, LONG)
        }
        5 => (host.gui_string(0x56f), color::WHITE, SHORT),
        6 => (host.gui_string(0xa5a3), color::WHITE, SHORT),
        _ => return,
    };
    host.add(Note { object, text, color: colour(bits), duration });
}

pub fn client_note<H: NoteHost + ?Sized>(host: &mut H, object: u32, kind: u8, value: i32) {
    note(host, object, kind, value);
}

// --- the HUD's list ------------------------------------------------------------------------------

/// The width gives a floating text, and the offsets from the reticle point (`fsub qword` 100.0 and 32.0).
pub const WIDTH: i32 = 200;
pub const LEFT_OF_POINT: f64 = 100.0;
pub const ABOVE_POINT: f64 = 32.0;
/// drops a text of the same object once has moved it up this many times.
pub const STACK: u8 = 6;
pub const FONT: &str = "fnt_d16x16";
pub const ALIGNMENT: u32 = 0x12;

/// What one frame shows of a text's object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectView {
    /// GetReticlePoint: GUI pixels (and depth); where a new text starts.
    pub reticle: [f32; 3],
    /// dispatch table : the object has a model in the scene.
    pub in_scene: bool,
    /// The model's (dispatch table (0xff, 1)) position and the module camera's projection of it (dispatch table
    /// : 0 to 1 across the GUI).
    pub model: [f32; 3],
    pub projected: [f32; 2],
}

/// What one frame reads of the module camera and the GUI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraView {
    /// Quaternion::zdir of the camera's orientation.
    pub zdir: [f32; 3],
    /// The camera's position.
    pub position: [f32; 3],
    pub gui: (i16, i16),
}

/// One CSWGuiFloatyText (0x15c bytes: a CSWGuiLabel, then its own fields).
#[derive(Clone, Debug, PartialEq)]
pub struct Floaty {
    pub object: u32,
    pub text: Vec<u8>,
    pub color: [f32; 3],
    pub time: f32,
    pub total: f32,
    /// : how many lines up the text has been moved, plus one.
    pub stack: u8,
    pub extent: [i32; 4],
    /// : the model's projected point last frame (shorts). None until one was taken: the game's block holds
    /// the heap's leftovers there when its object had no model when it was made.
    pub projected: Option<[i16; 2]>,
    /// bit 1.
    pub visible: bool,
    /// The text's alpha: time left over the whole.
    pub alpha: f32,
    /// The viewer's label for it (its GUI control; 0 in the model).
    pub handle: u32,
}

/// The model's projected point in GUI pixels: `fild` of the GUI size, `fmul dword`, `_ftol2_sse`, kept as a short.
fn pixels(gui: (i16, i16), p: [f32; 2]) -> [i16; 2] {
    [ftol(gui.0 as f64 * p[0] as f64) as i16, ftol(gui.1 as f64 * p[1] as f64) as i16]
}

impl Floaty {
    pub fn new(note: &Note, object: Option<&ObjectView>, gui: (i16, i16), line: i32) -> Floaty {
        let mut f = Floaty {
            object: note.object,
            text: note.text.clone(),
            color: note.color,
            time: note.duration,
            total: note.duration,
            stack: 1,
            extent: [0; 4],
            projected: None,
            visible: true,
            alpha: 1.0,
            handle: 0,
        };
        if let Some(o) = object {
            f.extent[2] = WIDTH;
            f.extent[3] = line;
            f.extent[1] = ftol((o.reticle[1] as f64 - ABOVE_POINT) - line as f64);
            f.extent[0] = ftol(o.reticle[0] as f64 - LEFT_OF_POINT);
            if o.in_scene {
                f.projected = Some(pixels(gui, o.projected));
            }
        }
        f
    }

    /// : one line up (the height off y) while the count, raised, stays below 6; false once it doesn't.
    pub fn bump(&mut self) -> bool {
        self.stack = self.stack.wrapping_add(1);
        if self.stack > 5 {
            return false;
        }
        self.extent[1] = self.extent[1].wrapping_sub(self.extent[3]);
        true
    }

    pub fn update(&mut self, dt: f32, object: Option<&ObjectView>, camera: &CameraView) -> bool {
        self.time = (self.time as f64 - dt as f64) as f32;
        if !(self.time > 0.0 || self.time.is_nan()) {
            return false;
        }
        if let Some(o) = object.filter(|o| o.in_scene) {
            let d = camera.zdir.map(|v| -v);
            let model = dot(o.model, d);
            let eye = dot(camera.position, d);
            if eye < model {
                let [x, y] = pixels(camera.gui, o.projected);
                let [ox, oy] = self.projected.unwrap_or([0, 0]);
                self.extent[1] = (y as i32 - oy as i32).wrapping_add(self.extent[1]);
                self.extent[0] = (x as i32 - ox as i32).wrapping_add(self.extent[0]);
                self.projected = Some([x, y]);
                self.visible = true;
            } else {
                self.visible = false;
            }
        }
        self.alpha = (self.time as f64 / self.total as f64) as f32;
        true
    }
}

/// CSWGuiMainInterface's floating texts, oldest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Floaties {
    pub texts: Vec<Floaty>,
}

impl Floaties {
    pub fn add(&mut self, note: &Note, object: Option<&ObjectView>, gui: (i16, i16), line: i32, handle: u32) -> Vec<Floaty> {
        let mut new = Floaty::new(note, object, gui, line);
        new.handle = handle;
        let mut dropped = Vec::new();
        let mut i = self.texts.len();
        while i > 0 {
            i -= 1;
            if self.texts[i].object == note.object && !self.texts[i].bump() {
                dropped.push(self.texts.remove(i));
            }
        }
        self.texts.push(new);
        dropped
    }

    pub fn update(&mut self, dt: f32, view: &dyn Fn(u32) -> Option<ObjectView>, camera: &CameraView) -> Vec<Floaty> {
        let mut gone = Vec::new();
        let mut i = self.texts.len();
        while i > 0 {
            i -= 1;
            let o = view(self.texts[i].object);
            if !self.texts[i].update(dt, o.as_ref(), camera) {
                gone.push(self.texts.remove(i));
            }
        }
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        option: Option<bool>,
        notes: Vec<Note>,
        asked: Vec<u32>,
    }

    impl NoteHost for Host {
        fn floating_numbers(&mut self) -> Option<bool> {
            self.option
        }
        fn gui_string(&mut self, n: u32) -> Vec<u8> {
            self.asked.push(n);
            format!("g{n:x}").into_bytes()
        }
        fn add(&mut self, note: Note) {
            self.notes.push(note);
        }
    }

    #[test]
    fn the_kinds_of_note() {
        let mut h = Host { option: Some(true), ..Default::default() };
        note(&mut h, 7, 0, -12);
        note(&mut h, 7, 1, 30);
        note(&mut h, 7, 3, 5);
        note(&mut h, 7, 4, -1);
        note(&mut h, 7, 2, 0);
        note(&mut h, 7, 7, 0);
        let texts: Vec<String> = h.notes.iter().map(|n| String::from_utf8_lossy(&n.text).into_owned()).collect();
        assert_eq!(texts, ["-12", "30", "g9697 5", "g7d9a -1", "g55d"]);
        assert_eq!(h.notes[0].color, colour(color::DAMAGE));
        assert_eq!(h.notes[1].color, colour(color::HEAL));
        assert_eq!(h.notes[2].duration, 3.0);
        assert_eq!(h.notes[4].duration, 1.5);
        // Options without the Floating Numbers bit: nothing; no options: the note.
        let mut h = Host { option: Some(false), ..Default::default() };
        note(&mut h, 7, 0, 1);
        assert!(h.notes.is_empty() && h.asked.is_empty());
        let mut h = Host::default();
        note(&mut h, 7, 6, 1);
        assert_eq!(h.notes[0].text, b"ga5a3");
    }

    fn view(reticle: [f32; 3], in_scene: bool, projected: [f32; 2]) -> ObjectView {
        ObjectView { reticle, in_scene, model: [0.0, 10.0, 0.0], projected }
    }

    fn note_of(object: u32) -> Note {
        Note { object, text: b"9".to_vec(), color: [1.0; 3], duration: 1.5 }
    }

    #[test]
    fn a_new_text_sits_above_the_reticle_point() {
        let f = Floaty::new(&note_of(1), Some(&view([640.4, 300.9, 0.5], true, [0.5, 0.25])), (1280, 720), 16);
        // x: ftol(640.4 - 100) = 540; y: ftol(300.9 - 32 - 16) = 252.
        assert_eq!(f.extent, [540, 252, 200, 16]);
        assert_eq!(f.projected, Some([640, 180]));
        // Without an object the label keeps its constructed extent.
        let f = Floaty::new(&note_of(1), None, (1280, 720), 16);
        assert_eq!(f.extent, [0; 4]);
        assert_eq!(Floaty::new(&note_of(1), Some(&view([1.0; 3], false, [0.0; 2])), (1280, 720), 16).projected, None);
    }

    #[test]
    fn a_new_text_moves_the_older_ones_of_its_object_up_and_drops_the_sixth() {
        let mut list = Floaties::default();
        let v = view([100.0, 200.0, 0.0], true, [0.1, 0.1]);
        for _ in 0..5 {
            list.add(&note_of(1), Some(&v), (1280, 720), 16, 0);
        }
        list.add(&note_of(2), Some(&v), (1280, 720), 16, 0);
        let ys: Vec<i32> = list.texts.iter().map(|f| f.extent[1]).collect();
        // 152 for a fresh one; each later text of object 1 moved the earlier up 16.
        assert_eq!(ys, [88, 104, 120, 136, 152, 152]);
        list.add(&note_of(1), Some(&v), (1280, 720), 16, 0);
        // The oldest of object 1 reached 6 and went; object 2's stayed.
        assert_eq!(list.texts.len(), 6);
        assert_eq!(list.texts.iter().filter(|f| f.object == 1).map(|f| f.stack).collect::<Vec<_>>(), [5, 4, 3, 2, 1]);
    }

    #[test]
    fn the_update_follows_the_model_and_fades_out() {
        let camera = CameraView { zdir: [0.0, -1.0, 0.0], position: [0.0, 0.0, 0.0], gui: (1280, 720) };
        let mut f = Floaty::new(&note_of(1), Some(&view([640.0, 360.0, 0.0], true, [0.5, 0.5])), (1280, 720), 16);
        assert!(f.update(0.5, Some(&view([0.0; 3], true, [0.6, 0.5])), &camera));
        // The model moved 128 pixels right: so did the text.
        assert_eq!((f.extent[0], f.projected, f.visible), (540 + 128, Some([768, 360]), true));
        assert_eq!(f.alpha, (1.0f64 / 1.5) as f32);
        // Behind the camera: hidden, not moved.
        let behind = ObjectView { model: [0.0, -5.0, 0.0], ..view([0.0; 3], true, [0.9, 0.9]) };
        assert!(f.update(0.5, Some(&behind), &camera));
        assert_eq!((f.extent[0], f.visible), (668, false));
        // The last 0.5 s: out.
        assert!(!f.update(0.5, None, &camera));
    }

    #[test]
    fn the_list_takes_out_what_ran_out() {
        let camera = CameraView { zdir: [0.0, 0.0, 1.0], position: [0.0; 3], gui: (800, 600) };
        let mut list = Floaties::default();
        list.add(&Note { duration: 3.0, ..note_of(1) }, None, (800, 600), 16, 0);
        list.add(&note_of(2), None, (800, 600), 16, 0);
        list.update(2.0, &|_| None, &camera);
        assert_eq!(list.texts.iter().map(|f| f.object).collect::<Vec<_>>(), [1]);
    }
}
