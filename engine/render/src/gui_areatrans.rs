//! CSWGuiInGameAreaTransition, the prompt that hangs over a door or trigger
//! that leads to another area: `areatrans_p.gui`'s three labels (LBL_TEXTBG, LBL_ICON
//! LBL_DESCRIPTION), where the engine puts them, what the description says and which colours it
//! draws with. The pure core; the panel is drawn by the GUI framework (tsl-gui) from the layout
//! file like every other screen, and CGuiInGame::GetAreaTranstionPosition (where the prompt
//! hangs, projected from the object the CSWCDoor / CSWCTrigger `UpdateAreaTransitionDisplay`
//! chose) is the HUD's.
//!
//! From the engine:

pub fn scale(width: i32) -> f32 {
    let over = if width - 0x3fe < 0 { 0 } else { width - 0x3fe };
    (over / 1024) as f32 * 0.5 + 1.0
}

/// `(int)(scale * value)` as the constructor computes it: the f32 scale widened and multiplied by
/// the double in the game's data, then `_ftol`.
fn px(scale: f32, value: f64) -> i32 {
    (scale as f64 * value) as i32
}

/// A rectangle of the layout (left, top, width, height).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

/// The extents the constructor sets: the panel and its three children (positions relative to the panel).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub panel: Rect,
    pub icon: Rect,
    pub description: Rect,
    pub backdrop: Rect,
}

/// The constructor's extents for a GUI `gui_width` wide, a
/// display `display_width` pixels wide and the panel's top from the layout
/// file (`panel_top`, 80 in areatrans_p).
pub fn layout(gui_width: i32, display_width: i32, panel_top: i32) -> Layout {
    let s = scale(display_width);
    let (pw, ph) = (px(s, 400.0), px(s, 82.0));
    let centre = |w: i32| pw / 2 - w / 2;
    let (iw, ih, it) = (px(s, 50.0), px(s, 50.0), px(s, 27.0));
    let (dw, dh, dt) = (px(s, 348.0), px(s, 20.0), px(s, 6.0));
    let (bw, bh) = (px(s, 400.0), px(s, 32.0));
    Layout {
        panel: Rect { left: gui_width / 2 - pw / 2, top: panel_top, width: pw, height: ph },
        icon: Rect { left: centre(iw), top: it, width: iw, height: ih },
        description: Rect { left: centre(dw), top: dt, width: dw, height: dh },
        backdrop: Rect { left: centre(bw), top: 0, width: bw, height: bh },
    }
}

/// SetTransitionObject's text from the object's name: after the first "-" and one more character,
/// else the whole name.
pub fn description_text(name: &str) -> String {
    match name.find('-') {
        Some(i) => {
            // Right(n): the last n characters, n = len - index - 2 (nothing when that is not positive).
            let n = name.len() as i64 - i as i64 - 2;
            if n <= 0 { String::new() } else { name.get(name.len() - n as usize..).unwrap_or_default().to_string() }
        }
        None => name.to_string(),
    }
}

/// The kind of object the prompt hangs over (CSWCObject +8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Object {
    /// Type 7: the server trigger's text.
    Trigger,
    /// Type 10: CSWCDoor::GetModelName.
    Door,
}

/// Which colours Draw uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    /// The layout's own (kept at construction): the party is together.
    Layout,
    Apart,
}

impl Tint {
    /// The apart colours Draw writes (None: the layout's kept ones): the backdrop's and the icon's
    /// border colour and the description's text colour.
    pub fn colours(self) -> Option<([f32; 3], [f32; 3])> {
        match self {
            Tint::Layout => None,
            Tint::Apart => Some((crate::gui_colours::GREY_35, crate::gui_colours::GREY)),
        }
    }
}

/// The id of "no object" in the engine.
pub const NONE: u32 = 0x7f00_0000;

/// The prompt's state.
#[derive(Clone, Debug)]
pub struct AreaTransition {
    /// : the object held (0x7f000000: none).
    pub object: u32,
    /// ..: the point the prompt hangs from.
    pub position: [f32; 3],
    /// The description label's text.
    pub text: String,
    /// : the panel's top from the layout.
    pub layout_top: i32,
}

impl AreaTransition {
    /// The constructor's state.
    pub fn new(layout_top: i32) -> AreaTransition {
        AreaTransition { object: NONE, position: [0.0; 3], text: String::new(), layout_top }
    }

    /// SetTransitionObject. `name` gives the object's name text when its id differs from the held
    /// one.
    pub fn set_transition_object(&mut self, id: u32, position: [f32; 3], name: impl FnOnce() -> Option<(Object, String)>) {
        if self.object != id {
            if let Some((_kind, name)) = name() {
                self.text = description_text(&name);
            }
            self.object = id;
        }
        self.position = position;
    }

    /// Draw's choices: the panel's top (the in-game GUI's when it has one) and the tint.
    pub fn draw(&self, gui_top: Option<i32>, party_together: bool) -> (i32, Tint) {
        (gui_top.unwrap_or(self.layout_top), if party_together { Tint::Layout } else { Tint::Apart })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_steps_every_1024_pixels_over_1022() {
        assert_eq!(scale(720), 1.0);
        assert_eq!(scale(1022), 1.0);
        assert_eq!(scale(1080), 1.0);
        assert_eq!(scale(2045), 1.0);
        assert_eq!(scale(2046), 1.5);
        assert_eq!(scale(3070), 2.0);
        assert_eq!(scale(0), 1.0);
    }

    #[test]
    fn the_layout_at_scale_one_is_the_gui_files_own() {
        // areatrans_p.gui: the panel 400 by 82 at top 80, the icon 175,27 50x50, the description 26,6 348x20, the backdrop 0,0 400x32.
        let l = layout(640, 480, 80);
        assert_eq!(l.panel, Rect { left: 120, top: 80, width: 400, height: 82 });
        assert_eq!(l.icon, Rect { left: 175, top: 27, width: 50, height: 50 });
        assert_eq!(l.description, Rect { left: 26, top: 6, width: 348, height: 20 });
        assert_eq!(l.backdrop, Rect { left: 0, top: 0, width: 400, height: 32 });
        // A wider GUI centres the panel.
        assert_eq!(layout(1280, 720, 80).panel.left, 440);
        // Scaled by 1.5 (a 2046-pixel client): every product truncated.
        let l = layout(640, 2046, 80);
        assert_eq!(l.panel, Rect { left: 20, top: 80, width: 600, height: 123 });
        assert_eq!(l.icon, Rect { left: 263, top: 40, width: 75, height: 75 });
        assert_eq!(l.description.width, 522);
        assert_eq!(l.description.left, 300 - 261);
    }

    #[test]
    fn the_text_after_the_first_dash_and_one_more_character() {
        assert_eq!(description_text("Telos - Citadel Station"), "Citadel Station");
        assert_eq!(description_text("Ebon Hawk"), "Ebon Hawk");
        assert_eq!(description_text("a-b"), "", "len 3, index 1: n = 0");
        assert_eq!(description_text("a- b"), "b");
        assert_eq!(description_text("x - y - z"), "y - z", "the first dash");
        assert_eq!(description_text("-"), "");
        assert_eq!(description_text(""), "");
    }

    #[test]
    fn the_text_is_rebuilt_only_for_a_new_object_and_the_position_always() {
        let mut p = AreaTransition::new(80);
        assert_eq!(p.object, NONE);
        let mut asked = 0;
        p.set_transition_object(7, [1.0, 2.0, 3.0], || {
            asked += 1;
            Some((Object::Door, "Telos - Exit".into()))
        });
        assert_eq!((p.text.as_str(), p.object, p.position), ("Exit", 7, [1.0, 2.0, 3.0]));
        p.set_transition_object(7, [4.0, 5.0, 6.0], || {
            asked += 1;
            None
        });
        assert_eq!((asked, p.text.as_str(), p.position), (1, "Exit", [4.0, 5.0, 6.0]));
        // An object that cannot be found: the id is kept, the text is not touched.
        p.set_transition_object(9, [0.0; 3], || None);
        assert_eq!((p.object, p.text.as_str()), (9, "Exit"));
    }

    #[test]
    fn draw_picks_the_top_and_the_tint() {
        let p = AreaTransition::new(80);
        assert_eq!(p.draw(None, true), (80, Tint::Layout));
        assert_eq!(p.draw(Some(33), false), (33, Tint::Apart));
        assert_eq!(Tint::Apart.colours(), Some(([0.35; 3], [0.4, 0.4, 0.3])));
        assert_eq!(Tint::Layout.colours(), None);
    }

    /// The sizes `layout` scales are areatrans_p.gui's own (the constructor reads each control's extent and
    /// multiplies it): the panel's and the three labels' widths and heights, the icon's and the
    /// description's tops. Skipped without the install.
    #[test]
    fn the_layouts_sizes_are_the_gui_files() {
        use tsl_formats::gff::{Gff, Struct, Value};
        let Some(dir) = crate::steam_install() else { return };
        let res = crate::resources::Resources::new(&dir, None, crate::resources::DEFAULT_TEXTURE_PACK).unwrap();
        let data = res.read("areatrans_p", "gui").ok().flatten().expect("areatrans_p.gui");
        let gff = Gff::parse(&data).unwrap();
        let rect = |s: &Struct| -> [i64; 4] {
            let Some(Value::Struct(e)) = s.get("EXTENT") else { panic!("no EXTENT") };
            ["LEFT", "TOP", "WIDTH", "HEIGHT"].map(|l| e.get(l).and_then(|v| v.as_int()).unwrap())
        };
        let Some(Value::List(controls)) = gff.root.get("CONTROLS") else { panic!("no CONTROLS") };
        let by_tag = |tag: &str| controls.iter().find(|c| matches!(c.get("TAG"), Some(Value::String(t)) if t == tag)).map(rect).expect(tag);
        let l = layout(640, 800, rect(&gff.root)[1] as i32);
        let panel = rect(&gff.root);
        assert_eq!([l.panel.top as i64, l.panel.width as i64, l.panel.height as i64], [panel[1], panel[2], panel[3]]);
        let (icon, desc, bg) = (by_tag("LBL_ICON"), by_tag("LBL_DESCRIPTION"), by_tag("LBL_TEXTBG"));
        assert_eq!([l.icon.top as i64, l.icon.width as i64, l.icon.height as i64], [icon[1], icon[2], icon[3]]);
        assert_eq!([l.description.top as i64, l.description.width as i64, l.description.height as i64], [desc[1], desc[2], desc[3]]);
        assert_eq!([l.backdrop.width as i64, l.backdrop.height as i64], [bg[2], bg[3]]);
    }

    /// areatrans_p.gui's tags are the ones the constructor loads. Skipped without the install.
    #[test]
    fn the_install_layout_has_the_three_labels() {
        let Some(dir) = std::env::var_os("TSL_DIR").map(std::path::PathBuf::from).or_else(crate::steam_install) else {
            eprintln!("skipped: no KOTOR II install");
            return;
        };
        if !dir.join("chitin.key").is_file() {
            eprintln!("skipped: no KOTOR II install");
            return;
        }
        let res = crate::resources::Resources::new(&dir, None, crate::resources::DEFAULT_TEXTURE_PACK).unwrap();
        let data = res.read("areatrans_p", "gui").ok().flatten().expect("areatrans_p.gui");
        let text = String::from_utf8_lossy(&data);
        for tag in ["LBL_TEXTBG", "LBL_ICON", "LBL_DESCRIPTION"] {
            assert!(text.contains(tag), "{tag}");
        }
    }
}
