//! Standalone GUI runtime (`MemWorld`): an owned 32-bit address space for `redemption --gui`.
//!
//! Runs `funcs` over memory owned in Rust without reading external process memory:
//! - owned heap allocator, `CExoString`, and `CExoArrayList` helpers;
//! - GFF reader over host-supplied `.gui` resources;
//! - host-supplied talk table, font metrics (`TXI`), and recorded text/image draw calls (`draws`).

use std::collections::{BTreeMap, HashMap};

use crate::addr;
use crate::funcs::{self, controls, panel as panel_fns};
use crate::obj::{manager, panel};
use crate::snapshot::Class;
use crate::vtables::VTABLES;
use crate::world::{BYTE, Conv, DWORD, FLOAT, GffList, INT, Mem, Res, Stop, World};

const PAGE: u32 = 0x1000;
/// Objects the GUI allocates and CExoString buffers.
const HEAP: u32 = 0x2000_0000;
const HEAP_END: u32 = 0x5000_0000;
/// Rust's temporaries (`World::scratch`), dropped by `reset_scratch` between calls.
const SCRATCH: u32 = 0x6000_0000;
const SCRATCH_END: u32 = 0x7000_0000;
/// The image range: globals read before anything wrote them read as zero, as the game's .bss.
const IMAGE: u32 = 0x0040_0000;
const IMAGE_END: u32 = 0x00c0_0000;
/// The synthetic vtables (renderer image, CResGFF) and their functions.
const SYNTH_VTABLES: u32 = 0x0d00_0000;
const IMAGE_VTABLE: u32 = SYNTH_VTABLES + 0x100;
const GFF_VTABLE: u32 = SYNTH_VTABLES + 0x200;
/// The text object's slots the world answers itself.
const STRING_DRAW: u32 = 0x0047_a130;
const STRING_DELETE: u32 = 0x0047_a1f0;
const STRING_SET_FONT: u32 = 0x0047_a400;
const STRING_DRAW_RECT: u32 = 0x0047_a800;
const STRING_DRAW_ALPHA: u32 = 0x0047_b500;
/// CAurTexture's and CAurTextureBasic's vtables (in `vtables`).
const TEXTURE_VTABLE: u32 = 0x0098_7fcc;
const TEXTURE_BASIC_VTABLE: u32 = 0x0098_8094;
const IMAGE_METHODS: u32 = 0x0e10_0000;

/// The game's functions outside the GUI code that it calls, as modelled here.
const GET_CLIENT_OPTIONS: u32 = 0x0072_fb00;
const GET_IN_GAME_GUI: u32 = 0x0073_f750;
const GET_SW_GUI_MANAGER: u32 = 0x0073_fea0;
const CRESGFF_DELETE: u32 = 0x0071_6fa0;
/// The compiler's shared stubs in the GUI's vtables (funcs::PURE).
const STUB_NOTHING: [u32; 3] = [0x0062_3320, 0x0040_e770, 0x0042_a470];
const STUB_ZERO: [u32; 2] = [0x0045_58a0, 0x0068_1880];
const STUB_THIS: u32 = 0x0045_8940;
const STUB_TRUE: u32 = 0x0040_e7d0;
const DISABLED_COLOR: [u32; 3] = [0x3e05_1eb8, 0x3f66_6666, 0x3f33_3333];
const HIGHLIGHT_COLOR: [u32; 3] = [0x3f33_3333, 0x3f33_3333, 0x3f19_999a];

/// What the standalone world asks of the engine around it.
pub trait Host {
    /// A .gui resource's bytes.
    fn gui(&mut self, name: &str) -> Option<Vec<u8>>;
    /// The talk table's text for a strref.
    fn tlk(&mut self, strref: u32) -> Vec<u8>;
    /// A texture's size in pixels (None: no such texture).
    fn texture_size(&mut self, name: &str) -> Option<(u32, u32)>;
    /// A font's metrics.
    fn font(&mut self, name: &str) -> Option<Font>;
    /// A font texture's TXI fields, as CAurFontInfo holds them (None: made from `font`, else
    /// a 16-pixel grid, so that text still measures).
    fn font_metrics(&mut self, _name: &str) -> Option<FontMetrics> {
        None
    }
    /// A texture's frames across and down (the TXI's numx and numy, CAurTextureBasic and
    /// ): an image's Draw insets its texture coordinates by half a frame's texel.
    fn texture_frames(&mut self, _name: &str) -> (i16, i16) {
        (1, 1)
    }
}

/// A font's TXI as CAurFontInfo::ParseField reads it: TXI units (100 pixels each), each
/// character's cell in texture coordinates (upper left, lower right: x, y, z).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FontMetrics {
    pub numchars: u32,
    pub fontheight: f32,
    pub baselineheight: f32,
    pub texturewidth: f32,
    pub spacing_r: f32,
    pub spacing_b: f32,
    pub upper_left: Vec<[f32; 3]>,
    pub lower_right: Vec<[f32; 3]>,
}

/// A font as the renderer measures text with it (from its TXI: 100 pixels to the unit).
#[derive(Clone, Debug)]
pub struct Font {
    /// The line height in pixels (fontheight).
    pub height: i32,
    /// Each character's advance in pixels (its cell's width plus spacingR).
    pub advance: Vec<f32>,
}

impl Font {
    /// The width of `text` in pixels.
    pub fn width(&self, text: &[u8]) -> f32 {
        text.iter().map(|&c| self.advance.get(c as usize).copied().unwrap_or(0.0)).sum()
    }
}

/// A function the host models at an address outside the GUI framework: a screen's own code the
/// framework calls through a dispatch table (the in-game screens' item entries, CSWGuiInGameItemEntry's
/// SetExtent and Draw), by the game's address.
pub type Extra<H> = fn(&mut MemWorld<H>, u32, &[u32]) -> Res<u32>;

/// A renderer text object's state, read from the game's layout (funcs/aurstring.rs `s`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GuiString {
    pub text: Vec<u8>,
    pub font: Vec<u8>,
    pub color: [f32; 3],
    pub alpha: f32,
    /// Bits 0-2 left, centre, right; bits 3-5 top, middle, bottom.
    pub alignment: u32,
    pub position: (i32, i32),
    pub size: (i32, i32),
    /// The lines WrapStrings broke the text into, as CAurGUIStringInternal::Draw walks them
    /// (a line cut inside a word ends with the hyphen Draw adds).
    pub lines: Vec<Vec<u8>>,
    /// The rest of what CAurGUIStringInternal::Draw reads (drawworld.rs rebuilds the object from
    /// these): the lines' widths and lengths as the object's lists hold them, its scale
    /// the font scale it was made with, the cursor, and the six font handles' texture
    /// names (the font, its 2x and 3x versions, the three "_ps" alternates; empty for none).
    pub widths: Vec<i32>,
    pub lengths: Vec<i32>,
    pub scale: f32,
    pub font_scale: f32,
    pub cursor: i16,
    pub fonts: [Vec<u8>; 6],
}

/// One thing the renderer was asked to draw, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Draw {
    /// An image's Draw or DrawBuffered: the texture over (x, y, w, h), flipped (4 vertically,
    /// 8 horizontally) and turned by `angle` degrees, tinted and faded.
    Image { name: Vec<u8>, x: i32, y: i32, w: i32, h: i32, flip: u32, angle: f32, color: [f32; 3], alpha: f32 },
    /// A text object drawn with an alpha.
    Text { string: GuiString, alpha: f32 },
    /// AurGUIOpenViewport: a viewport at (x, y) in the open one (viewports nest: each one's
    /// origin is its parent's plus its x and y), w x h. What follows is drawn relative to its
    /// origin and clipped to it (to it alone: a child can reach outside its parent). It is
    /// filled with `color` at `alpha` first unless the colour is (-1, -1, -1) or the alpha
    /// rounds to 0 in 255ths; (-2, -2, -2) fills black at 150/255.
    Viewport { x: i32, y: i32, w: i32, h: i32, color: [f32; 3], alpha: f32 },
    /// AurGUICloseViewport: back to the parent viewport.
    CloseViewport,
    /// An image's DrawBuffered (the border's corners and edges): added to the renderer's batch of
    /// quads, drawn at the next flush (or when the batch's texture, colour flag or alpha changes).
    Buffered { name: Vec<u8>, x: i32, y: i32, w: i32, h: i32, flip: u32, angle: f32, color: [f32; 3], alpha: f32 },
    /// : the batch of buffered quads drawn (with this alpha when it has no colour).
    Flush { alpha: f32 },
}

/// A font the host gives only as metrics: a texture 1/100 wide in TXI units, so that a cell as
/// wide as the advance measures the advance in pixels.
fn metrics_of_font(f: &Font) -> FontMetrics {
    let upper_left = (0..f.advance.len()).map(|_| [0.0, 1.0, 0.0]).collect();
    let lower_right = f.advance.iter().map(|&a| [a, 0.0, 0.0]).collect();
    FontMetrics { numchars: f.advance.len() as u32, fontheight: f.height as f32 / 100.0, baselineheight: f.height as f32 / 100.0, texturewidth: 0.01, spacing_r: 0.0, spacing_b: 0.0, upper_left, lower_right }
}

/// A 16-pixel font of 8-pixel cells (a font the host has nothing for).
fn grid_metrics() -> FontMetrics {
    let upper_left = (0..256).map(|_| [0.0, 1.0, 0.0]).collect();
    let lower_right = (0..256).map(|_| [8.0, 0.0, 0.0]).collect();
    FontMetrics { numchars: 256, fontheight: 0.16, baselineheight: 0.16, texturewidth: 0.01, spacing_r: 0.0, spacing_b: 0.0, upper_left, lower_right }
}

/// A panel built from a .gui, and its controls by tag.
#[derive(Clone, Debug)]
pub struct Built {
    pub panel: u32,
    pub controls: Vec<(String, Class, u32)>,
}

impl Built {
    /// The control with this tag.
    pub fn control(&self, tag: &str) -> Option<u32> {
        self.controls.iter().find(|c| c.0.eq_ignore_ascii_case(tag)).map(|c| c.2)
    }

    /// The tag of the control at `at`.
    pub fn tag(&self, at: u32) -> Option<&str> {
        self.controls.iter().find(|c| c.2 == at).map(|c| c.0.as_str())
    }
}

pub struct MemWorld<H: Host> {
    pub host: H,
    pages: HashMap<u32, Box<[u8; PAGE as usize]>>,
    heap_next: u32,
    live_allocs: HashMap<u32, u32>,
    /// Free lists for power-of-two slab classes: 16, 32, 64, 128, 256, 512, 1024, 2048 bytes.
    small_free: [Vec<u32>; 8],
    /// Live allocation count per 4 KB slab page (when 0, excess pages are unmapped and reclaimed).
    page_live: HashMap<u32, u32>,
    /// Coalesced free runs of whole 4 KB heap pages: start_addr -> page_count.
    free_page_runs: BTreeMap<u32, u32>,
    scratch_next: u32,
    gffs: HashMap<u32, RawGff>,
    /// The font textures (CAurTextureBasic, with their CAurFontInfo) by lowercase name.
    basics: HashMap<Vec<u8>, u32>,
    images: HashMap<u32, Vec<u8>>,
    /// What the renderer was asked to draw since the last `take_draws`.
    pub draws: Vec<Draw>,
    /// The GUI manager.
    pub manager: u32,
    /// Functions the host models (`Extra`), by address: called where the game's would be.
    pub extra: HashMap<u32, Extra<H>>,
    /// The GUI sounds' sources `load_gui_sounds` made, in guisounds.2da's row order.
    gui_sources: Vec<u32>,
    /// The rows of the sounds played since `take_gui_sounds` (CExoSoundSource::Play on a
    /// row's source, which PlayGuiSound calls).
    gui_played: Vec<usize>,
    pub text_input: bool,
    /// Milliseconds, as CExoTimers::GetLowResolutionTimer answers (the host advances it).
    pub clock_ms: u32,
    /// Every event that reached CSWGuiControl::HandleInputEvent since the last `take_events`: the control
    /// the event and its flag, in order. In the game the handlers AddEvent registered run from there; the standalone's
    /// screens keep their handlers in Rust, and this tells them which controls the framework itself clicked (0x27 on a
    /// release over the pressed control, not one on a scroll bar's arrow).
    pub events: Vec<(u32, u32, u32)>,
}

impl<H: Host> MemWorld<H> {
    /// The world with the game's start-up state: vtables and globals, the client app, and a
    /// GUI manager sized `width` x `height`.
    pub fn new(host: H, width: i16, height: i16) -> Res<MemWorld<H>> {
        let mut w = MemWorld {
            host,
            pages: HashMap::new(),
            heap_next: HEAP,
            live_allocs: HashMap::new(),
            small_free: Default::default(),
            page_live: HashMap::new(),
            free_page_runs: BTreeMap::new(),
            scratch_next: SCRATCH,
            gffs: HashMap::new(),
            basics: HashMap::new(),
            images: HashMap::new(),
            draws: Vec::new(),
            manager: 0,
            extra: HashMap::new(),
            gui_sources: Vec::new(),
            gui_played: Vec::new(),
            text_input: false,
            clock_ms: 0,
            events: Vec::new(),
        };
        for &(at, slots) in VTABLES {
            for (i, &f) in slots.iter().enumerate() {
                w.w32(at + 4 * i as u32, f)?;
            }
        }
        for slot in 0..0x20 {
            w.w32(IMAGE_VTABLE + 4 * slot, IMAGE_METHODS + 4 * slot)?;
        }
        w.w32(GFF_VTABLE, CRESGFF_DELETE)?;
        // The globals' initial values (.data) and the static initializers' colours.
        w.wi32(addr::DESIGN_WIDTH, 800)?;
        w.wi32(addr::DESIGN_HEIGHT, 600)?;
        w.wf32(addr::PULSE_ALPHA, 1.0)?;
        w.wf32(addr::PULSE_TIMER, 0.75)?;
        w.wf32(addr::ARROW_ALPHA, 1.0)?;
        w.wf32(addr::ARROW_TIMER, 0.75)?;
        w.wf32(funcs::draw::FLUSH_ARG, 1.0)?;
        for i in 0..3 {
            w.w32(addr::DISABLED_COLOR + 4 * i, DISABLED_COLOR[i as usize])?;
            w.w32(addr::HIGHLIGHT_COLOR + 4 * i, HIGHLIGHT_COLOR[i as usize])?;
            // The no-fill colour (-1, -1, -1),.
            w.wf32(funcs::slots::NO_FILL + 4 * i, -1.0)?;
        }
        // The client app: CClientExoApp (+4) -> CClientExoAppInternal (+4 options, the
        // in-game GUI, none here, the GUI manager). Tooltips on, after half a second.
        let apps = w.alloc(0x100)?;
        let app = w.alloc(0x100)?;
        let internal = w.alloc(0x1000)?;
        let options = w.alloc(0x200)?;
        w.w32(apps + 4, app)?;
        w.w32(app + 4, internal)?;
        w.w32(internal + 4, options)?;
        w.w32(options + 0x1c, 1 << 10)?;
        w.wf32(options + 0xc, 0.5)?;
        w.w32(addr::APP_MANAGER, apps)?;
        // The exo base (its +4 the timers HandleInputEvent asks) and the resource manager
        let base = w.alloc(0x40)?;
        let timers = w.alloc(0x10)?;
        w.w32(base + 4, timers)?;
        w.w32(funcs::dispatch::EXO_BASE, base)?;
        let resman = w.alloc(0x100)?;
        w.w32(funcs::dispatch::RESMAN, resman)?;
        // The manager as CSWGuiManager::CSWGuiManager leaves it (no tooltip panel, no cursor
        // model here).
        let m = w.alloc(0xa8)?;
        w.w32(m + manager::CURSOR, 1)?;
        w.wf32(m + manager::TOOLTIP_DELAY, 0.5)?;
        w.w32(addr::MANAGER, m)?;
        w.w32(internal + 0x274, m)?;
        w.manager = m;
        w.set_size(width, height)?;
        Ok(w)
    }

    /// CSWGuiManager::LoadGuiSounds' table for `rows` sounds: the manager's count and
    /// array with a source for each row, so PlayGuiSound finds them. Playing one is
    /// recorded (`take_gui_sounds`); the host plays the sound. Without this the table is empty
    /// and PlayGuiSound does nothing, as in a manager that never loaded guisounds.2da.
    pub fn load_gui_sounds(&mut self, rows: &[bool]) -> Res<()> {
        let m = self.manager;
        let old_table = self.r32(m + manager::SOUNDS)?;
        let old_sources = std::mem::take(&mut self.gui_sources);
        for src in old_sources {
            if src != 0 {
                self.free_heap(src);
            }
        }
        if old_table != 0 {
            self.free_heap(old_table);
        }
        // Up to 254 rows (0xff is the "no sound" sentinel).
        let count = rows.len().min(254);
        let table = self.alloc(4 * count.max(1) as u32)?;
        for (i, &present) in rows.iter().take(count).enumerate() {
            // A row without a sound has no source (LoadGuiSounds skips an empty cell).
            let source = if present { self.alloc(8)? } else { 0 };
            self.w32(table + 4 * i as u32, source)?;
            self.gui_sources.push(source);
        }
        self.w32(m + manager::SOUNDS, table)?;
        self.w8(m + manager::SOUND_COUNT, count as u8)?;
        Ok(())
    }

    /// The events delivered to controls since the last call (`events`).
    pub fn take_events(&mut self) -> Vec<(u32, u32, u32)> {
        std::mem::take(&mut self.events)
    }

    /// The rows of the GUI sounds played since the last call.
    pub fn take_gui_sounds(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.gui_played)
    }

    /// The GUI's size: the window's and the manager's.
    pub fn set_size(&mut self, width: i16, height: i16) -> Res<()> {
        self.wi32(addr::SCREEN_WIDTH, i32::from(width))?;
        self.wi32(addr::SCREEN_HEIGHT, i32::from(height))?;
        let m = self.manager;
        self.w16(m + manager::WIDTH, width as u16)?;
        self.w16(m + manager::HEIGHT, height as u16)?;
        Ok(())
    }

    /// Drops every temporary `scratch` handed out (none outlives the call it was made for).
    pub fn reset_scratch(&mut self) {
        self.pages.retain(|&p, _| !(SCRATCH..SCRATCH_END).contains(&p));
        self.scratch_next = SCRATCH;
    }

    /// Builds a panel the way a screen's LoadFromLayout does: CSWGuiPanel's constructor,
    /// StartLoadFromLayout(`gui`, 1, 1), each control (constructed by its class) loaded by its
    /// tag in order with LoadControl(control, tag, 1, 1), StopLoadFromLayout.
    pub fn build_panel(&mut self, gui: &str, controls: &[(&str, Class)]) -> Res<Built> {
        let p = self.new_panel()?;
        self.start_load(p, gui, 1, 1)?;
        let mut built = Vec::new();
        for &(tag, class) in controls {
            let c = self.new_control(class)?;
            self.load_control(p, c, tag, 1, 1)?;
            built.push((tag.to_string(), class, c));
        }
        self.stop_load(p)?;
        Ok(Built { panel: p, controls: built })
    }

    /// A new CSWGuiPanel (operator new and its constructor) on the manager.
    pub fn new_panel(&mut self) -> Res<u32> {
        let m = self.manager;
        let p = self.ccall(addr::OPERATOR_NEW, &[panel::SIZE])?;
        self.tcall(PANEL_CTOR, p, &[m])?;
        Ok(p)
    }

    /// A new control of `class` (operator new and the class's constructor).
    pub fn new_control(&mut self, class: Class) -> Res<u32> {
        let c = self.ccall(addr::OPERATOR_NEW, &[class.size()])?;
        if class == Class::LabelHilight {
            controls::label_hilight_ctor(self, c)?;
        } else {
            self.tcall(class.ctor(), c, &[])?;
        }
        Ok(c)
    }

    /// CSWGuiPanel::StartLoadFromLayout(`gui`, `scale`, `center`).
    pub fn start_load(&mut self, p: u32, gui: &str, scale: u32, center: u32) -> Res<()> {
        let resref = self.scratch(16)?;
        self.write(resref, &funcs::draw::resref_of(gui.as_bytes()))?;
        self.tcall(START_LOAD, p, &[resref, scale, center])?;
        self.reset_scratch();
        Ok(())
    }

    /// (CSWGuiPanel's LoadControl): `c` loaded from the.gui's control `tag`.
    pub fn load_control(&mut self, p: u32, c: u32, tag: &str, add: u32, scale: u32) -> Res<()> {
        let t = self.scratch(8)?;
        self.exo_init(t, tag.as_bytes())?;
        self.tcall(LOAD_CONTROL, p, &[c, t, add, scale])?;
        self.reset_scratch();
        Ok(())
    }

    /// CSWGuiPanel::StopLoadFromLayout.
    pub fn stop_load(&mut self, p: u32) -> Res<()> {
        self.tcall(STOP_LOAD, p, &[])?;
        self.reset_scratch();
        Ok(())
    }

    /// What was drawn since the last call.
    pub fn take_draws(&mut self) -> Vec<Draw> {
        std::mem::take(&mut self.draws)
    }

    /// A text object's state (None when `at` isn't one).
    pub fn string(&mut self, at: u32) -> Option<GuiString> {
        self.gui_string(at).ok().flatten()
    }

    /// The text object at `at` as its fields hold it, its lines as Draw walks them.
    fn gui_string(&mut self, at: u32) -> Res<Option<GuiString>> {
        use funcs::aurstring::s;
        if at == 0 || self.r32(at)? != funcs::aurstring::STRING_VTABLE {
            return Ok(None);
        }
        let text_at = self.r32(at + s::TEXT)?;
        let text = self.c_text(text_at)?;
        let font_handle = self.r32(at + s::FONT)?;
        let font = self.texture_name(font_handle)?;
        let color = self.vector(at + s::COLOR)?;
        let alignment = self.r8(at + s::ALIGNMENT)? as u32;
        let position = (self.ri32(at + s::X)?, self.ri32(at + s::Y)?);
        let size = (self.ri32(at + s::W)?, self.ri32(at + s::H)?);
        let count = self.ri32(at + s::LINE_COUNT)?.clamp(0, 0x1000);
        let data = self.r32(at + s::LENGTHS)?;
        let mut lines = Vec::new();
        let mut p = 0usize;
        for i in 0..count {
            let n = self.ri32(data + 4 * i as u32)?;
            let len = n.unsigned_abs() as usize;
            let mut line: Vec<u8> = text.get(p.min(text.len())..(p + len).min(text.len())).unwrap_or_default().to_vec();
            if n < 0 {
                line.push(b'-');
            }
            lines.push(line);
            p += len;
            if matches!(text.get(p), Some(b'\n') | Some(b' ')) {
                p += 1;
            }
        }
        let list = |w: &mut Self, at: u32| -> Res<Vec<i32>> {
            let n = w.ri32(at + 4)?.clamp(0, 0x1000);
            let data = w.r32(at)?;
            (0..n).map(|i| w.ri32(data + 4 * i as u32)).collect()
        };
        let widths = list(self, at + s::WIDTHS)?;
        let lengths = list(self, at + s::LENGTHS)?;
        let mut fonts: [Vec<u8>; 6] = Default::default();
        for (i, f) in fonts.iter_mut().enumerate() {
            let h = self.r32(at + s::FONT + 4 * i as u32)?;
            *f = self.texture_name(h)?;
        }
        Ok(Some(GuiString {
            text,
            font,
            color,
            alpha: 1.0,
            alignment,
            position,
            size,
            lines,
            widths,
            lengths,
            scale: self.rf32(at + s::SCALE)?,
            font_scale: self.rf32(at + s::FONT_SCALE)?,
            cursor: self.ri16(at + s::CURSOR)?,
            fonts,
        }))
    }

    /// A font handle's texture name.
    fn texture_name(&mut self, handle: u32) -> Res<Vec<u8>> {
        if handle == 0 {
            return Ok(Vec::new());
        }
        let basic = self.r32(handle + 0x10)?;
        if basic == 0 {
            return Ok(Vec::new());
        }
        self.c_text(basic + 0x7c)
    }

    /// The font texture `name` (a CAurTextureBasic, one per name) with its CAurFontInfo.
    fn font_basic(&mut self, name: &[u8]) -> Res<u32> {
        let key = name.to_ascii_lowercase();
        if let Some(&b) = self.basics.get(&key) {
            return Ok(b);
        }
        let text = String::from_utf8_lossy(&key).to_string();
        let metrics = match self.host.font_metrics(&text) {
            Some(m) => m,
            None => match self.host.font(&text) {
                Some(f) => metrics_of_font(&f),
                None => grid_metrics(),
            },
        };
        let info = self.alloc(0x30)?;
        self.w32(info, metrics.numchars)?;
        for (off, v) in [(4u32, metrics.fontheight), (8, metrics.baselineheight), (0xc, metrics.texturewidth), (0x10, metrics.spacing_r), (0x14, metrics.spacing_b)] {
            self.wf32(info + off, v)?;
        }
        for (off, cells) in [(0x18u32, &metrics.upper_left), (0x24, &metrics.lower_right)] {
            // 256 entries at least: the code indexes them by any byte.
            let n = cells.len().max(256) as u32;
            let data = self.alloc(12 * n)?;
            for (i, c) in cells.iter().enumerate() {
                for k in 0..3 {
                    self.wf32(data + 12 * i as u32 + 4 * k, c[k as usize])?;
                }
            }
            self.w32(info + off, data)?;
            self.w32(info + off + 4, cells.len() as u32)?;
            self.w32(info + off + 8, n)?;
        }
        let basic = self.alloc(0x100)?;
        self.w32(basic, TEXTURE_BASIC_VTABLE)?;
        self.w32(basic + 0x38, info)?;
        let n = key.len().min(31);
        self.write(basic + 0x7c, &key[..n])?;
        self.basics.insert(key, basic);
        Ok(basic)
    }

    fn page(&mut self, at: u32, create: bool) -> Res<&mut [u8; PAGE as usize]> {
        let p = at & !(PAGE - 1);
        let mapped = create || (IMAGE..IMAGE_END).contains(&p) || (SYNTH_VTABLES..IMAGE_METHODS).contains(&p);
        match self.pages.entry(p) {
            std::collections::hash_map::Entry::Occupied(e) => Ok(e.into_mut()),
            std::collections::hash_map::Entry::Vacant(e) if mapped => Ok(e.insert(Box::new([0u8; PAGE as usize]))),
            std::collections::hash_map::Entry::Vacant(_) => Err(Stop::Fault(at)),
        }
    }

    fn bump(next: &mut u32, end: u32, size: u32) -> Res<u32> {
        let at = *next;
        let size = size.max(1).div_ceil(16) * 16;
        if at.checked_add(size).is_none_or(|e| e > end) {
            return Err(Stop::Declined("out of memory"));
        }
        *next = at + size;
        Ok(at)
    }

    fn alloc_heap_pages(&mut self, count: u32) -> Res<u32> {
        let found = self.free_page_runs.iter().find(|&(_, &len)| len >= count).map(|(&start, &len)| (start, len));
        let start = if let Some((start, len)) = found {
            self.free_page_runs.remove(&start);
            if len > count {
                self.free_page_runs.insert(start + count * PAGE, len - count);
            }
            start
        } else {
            let bytes = count.checked_mul(PAGE).ok_or(Stop::Declined("out of memory"))?;
            let at = self.heap_next;
            let next = at.checked_add(bytes).filter(|&e| e <= HEAP_END).ok_or(Stop::Declined("out of memory"))?;
            self.heap_next = next;
            at
        };
        for i in 0..count {
            let page_addr = start + i * PAGE;
            self.pages.insert(page_addr, Box::new([0u8; PAGE as usize]));
        }
        Ok(start)
    }

    fn release_heap_pages(&mut self, mut start: u32, mut count: u32) {
        if count == 0 {
            return;
        }
        for i in 0..count {
            self.pages.remove(&(start + i * PAGE));
        }
        // Coalesce with immediately preceding free run.
        if let Some((&prev_start, &prev_len)) = self.free_page_runs.range(..start).next_back()
            && prev_start.checked_add(prev_len.saturating_mul(PAGE)) == Some(start)
        {
            self.free_page_runs.remove(&prev_start);
            start = prev_start;
            count = count.saturating_add(prev_len);
        }
        // Coalesce with immediately following free run.
        let end = start.saturating_add(count.saturating_mul(PAGE));
        if let Some(next_len) = self.free_page_runs.remove(&end) {
            count = count.saturating_add(next_len);
        }
        let end = start.saturating_add(count.saturating_mul(PAGE));
        if end == self.heap_next {
            self.heap_next = start;
        } else {
            self.free_page_runs.insert(start, count);
        }
    }

    fn alloc_heap(&mut self, size: u32) -> Res<u32> {
        let req = size.max(1);
        if req <= 2048 {
            let class = req.max(16).next_power_of_two();
            let ci = (class.trailing_zeros() as usize) - 4;
            let ptr = if let Some(ptr) = self.small_free[ci].pop() {
                let page_addr = ptr & !(PAGE - 1);
                let off = (ptr & (PAGE - 1)) as usize;
                let page = self.page(page_addr, true)?;
                page[off..off + class as usize].fill(0);
                *self.page_live.entry(page_addr).or_insert(0) += 1;
                ptr
            } else {
                let page_addr = self.alloc_heap_pages(1)?;
                let slots = PAGE / class;
                for slot in (1..slots).rev() {
                    self.small_free[ci].push(page_addr + slot * class);
                }
                self.page_live.insert(page_addr, 1);
                page_addr
            };
            self.live_allocs.insert(ptr, class);
            Ok(ptr)
        } else {
            let num_pages = req.div_ceil(PAGE);
            let alloc_size = num_pages.checked_mul(PAGE).ok_or(Stop::Declined("out of memory"))?;
            let ptr = self.alloc_heap_pages(num_pages)?;
            self.live_allocs.insert(ptr, alloc_size);
            Ok(ptr)
        }
    }

    fn free_heap(&mut self, ptr: u32) {
        if ptr == 0 {
            return;
        }
        let Some(size) = self.live_allocs.remove(&ptr) else { return };
        if size <= 2048 {
            let ci = (size.trailing_zeros() as usize) - 4;
            let page_addr = ptr & !(PAGE - 1);
            self.small_free[ci].push(ptr);
            let slots_per_page = (PAGE / size) as usize;
            let became_empty = match self.page_live.get_mut(&page_addr) {
                Some(live) => {
                    *live = live.saturating_sub(1);
                    *live == 0
                }
                None => true,
            };
            // Keep at most one hot page cached per small size class; reclaim every extra empty page.
            if became_empty && self.small_free[ci].len() > slots_per_page {
                self.small_free[ci].retain(|&addr| (addr & !(PAGE - 1)) != page_addr);
                self.page_live.remove(&page_addr);
                self.release_heap_pages(page_addr, 1);
            }
        } else {
            self.release_heap_pages(ptr, size / PAGE);
        }
    }

    /// Number of currently mapped 4 KB pages in this world (diagnostic / test helper).
    pub fn mapped_pages(&self) -> usize {
        self.pages.len()
    }

    /// Number of currently live heap allocations tracked by this world.
    pub fn live_allocations(&self) -> usize {
        self.live_allocs.len()
    }

    fn map(&mut self, at: u32, size: u32) -> Res<()> {
        let mut p = at & !(PAGE - 1);
        while p < at + size.max(1) {
            self.page(p, true)?;
            p += PAGE;
        }
        Ok(())
    }

    fn c_text(&mut self, at: u32) -> Res<Vec<u8>> {
        if at == 0 {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        loop {
            let b = self.r8(at + out.len() as u32)?;
            if b == 0 || out.len() > 0x10000 {
                return Ok(out);
            }
            out.push(b);
        }
    }

    fn vector(&mut self, at: u32) -> Res<[f32; 3]> {
        if at == 0 {
            return Ok([0.0; 3]);
        }
        Ok([self.rf32(at)?, self.rf32(at + 4)?, self.rf32(at + 8)?])
    }

    /// The renderer image object's methods.
    fn image_method(&mut self, slot: u32, this: u32, args: &[u32]) -> Res<u32> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        match slot {
            0x04 => {
                self.images.remove(&this);
                if a(0) & 1 != 0 {
                    self.free_heap(this);
                }
                Ok(this)
            }
            0x0c | 0x10 => {
                let name = self.images.get(&this).cloned().unwrap_or_default();
                let (w, h) = self.host.texture_size(&String::from_utf8_lossy(&name)).unwrap_or((0, 0));
                Ok(if slot == 0x10 { w } else { h })
            }
            0x24 => {
                let name = self.images.get(&this).cloned().unwrap_or_default();
                let color = self.vector(a(6))?;
                self.draws.push(Draw::Buffered {
                    name,
                    x: a(0) as i32,
                    y: a(1) as i32,
                    w: a(2) as i32,
                    h: a(3) as i32,
                    flip: a(4),
                    angle: f32::from_bits(a(5)),
                    color,
                    alpha: f32::from_bits(a(7)),
                });
                Ok(0)
            }
            0x14 | 0x18 | 0x20 => {
                let name = self.images.get(&this).cloned().unwrap_or_default();
                let color = self.vector(a(6))?;
                self.draws.push(Draw::Image {
                    name,
                    x: a(0) as i32,
                    y: a(1) as i32,
                    w: a(2) as i32,
                    h: a(3) as i32,
                    flip: a(4),
                    angle: f32::from_bits(a(5)),
                    color,
                    alpha: f32::from_bits(a(7)),
                });
                Ok(0)
            }
            _ => Ok(0),
        }
    }
}

const PANEL_CTOR: u32 = 0x0040_e5a0;
const START_LOAD: u32 = 0x0040_ee40;
const LOAD_CONTROL: u32 = 0x0040_f620;
const STOP_LOAD: u32 = 0x0040_f5a0;

impl<H: Host> World for MemWorld<H> {
    fn read(&mut self, at: u32, out: &mut [u8]) -> Res<()> {
        let mut done = 0;
        while done < out.len() {
            let a = at.wrapping_add(done as u32);
            let off = (a & (PAGE - 1)) as usize;
            let n = (PAGE as usize - off).min(out.len() - done);
            let page = self.page(a, false)?;
            out[done..done + n].copy_from_slice(&page[off..off + n]);
            done += n;
        }
        Ok(())
    }

    fn write(&mut self, at: u32, data: &[u8]) -> Res<()> {
        let mut done = 0;
        while done < data.len() {
            let a = at.wrapping_add(done as u32);
            let off = (a & (PAGE - 1)) as usize;
            let n = (PAGE as usize - off).min(data.len() - done);
            let page = self.page(a, false)?;
            page[off..off + n].copy_from_slice(&data[done..done + n]);
            done += n;
        }
        Ok(())
    }

    fn call(&mut self, f: u32, _conv: Conv, this: u32, args: &[u32]) -> Res<u32> {
        if f == funcs::core::F_CONTROL_HANDLE_INPUT {
            // Bounded: the viewer takes them with each mouse action; a world nobody drains keeps the last ones.
            if self.events.len() >= 4096 {
                self.events.drain(..2048);
            }
            self.events.push((this, args.first().copied().unwrap_or(0), args.get(1).copied().unwrap_or(0)));
        }
        if let Some(e) = funcs::find(f) {
            return (e.run)(self, this, args);
        }
        if let Some(run) = self.extra.get(&f).copied() {
            return run(self, this, args);
        }
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        match f {
            addr::OPERATOR_NEW => self.alloc(a(0)),
            addr::OPERATOR_DELETE => {
                self.free_heap(a(0));
                Ok(0)
            }
            GET_CLIENT_OPTIONS | GET_IN_GAME_GUI | GET_SW_GUI_MANAGER => {
                let internal = self.r32(this + 4)?;
                let off = match f {
                    GET_CLIENT_OPTIONS => 4,
                    GET_IN_GAME_GUI => 0x40,
                    _ => 0x274,
                };
                self.r32(internal + off)
            }
            _ if STUB_NOTHING.contains(&f) || STUB_ZERO.contains(&f) => Ok(0),
            STUB_THIS => Ok(this),
            STUB_TRUE => Ok(1),
            addr::SOUND_PLAY => {
                // CExoSoundSource::Play on one of the table's sources: the host hears which row.
                if let Some(row) = self.gui_sources.iter().position(|&s| s == this) {
                    self.gui_played.push(row);
                }
                Ok(0)
            }
            addr::AUR_MAKE_CURRENT | funcs::lists::F_WRAP_FEEDBACK => Ok(0),
            // : the buffered quads drawn (redemption draw world runs the standalone flow).
            funcs::draw::AUR_FLUSH => {
                self.draws.push(Draw::Flush { alpha: f32::from_bits(a(0)) });
                Ok(0)
            }
            // CClientExoApp::GetInputClass: CClientExoAppInternal.
            funcs::dispatch::F_GET_INPUT_CLASS => {
                let internal = self.r32(this + 4)?;
                self.r32(internal + 0x9c)
            }
            // CExoTimers::GetLowResolutionTimer: the host's clock (`clock_ms`).
            funcs::dispatch::F_LOW_RES_TIMER => Ok(self.clock_ms),
            // CExoResMan::RemoveResourceImageFile: the host's resources are its own.
            funcs::dispatch::F_REMOVE_RESOURCE_IMAGE => Ok(0),
            // CExoInput's text entry (an edit box's focus): the host reads `text_input`.
            funcs::slots::F_TEXT_INPUT_ON => {
                self.text_input = true;
                Ok(0)
            }
            funcs::slots::F_TEXT_INPUT_OFF => {
                self.text_input = false;
                Ok(0)
            }
            // _isalpha in the C locale (the English game's): _pctype's upper (0x101) and lower
            // (0x102) letters.
            funcs::aurstring::F_ISALPHA => {
                let c = a(0) as u8;
                Ok(if c.is_ascii_uppercase() { 0x101 } else if c.is_ascii_lowercase() { 0x102 } else { 0 })
            }
            panel_fns::AUR_START_LAYER | panel_fns::AUR_STOP_LAYER => Ok(0),
            panel_fns::AUR_OPEN_VIEWPORT => {
                // AurGUIOpenViewport refuses a rectangle with nothing on the screen
                // (its x and y, relative to the open viewport, are checked against the window's
                // size) and opens nothing; the callers then skip their drawing.
                let (x, y, w, h) = (a(0) as i32, a(1) as i32, a(2) as i32, a(3) as i32);
                let (sw, sh) = (self.ri32(addr::SCREEN_WIDTH)?, self.ri32(addr::SCREEN_HEIGHT)?);
                if x.wrapping_add(w) < 0 || y.wrapping_add(h) < 0 || w <= 0 || h <= 0 || x >= sw || y >= sh {
                    return Ok(0);
                }
                let color = self.vector(a(4))?;
                self.draws.push(Draw::Viewport { x, y, w, h, color, alpha: f32::from_bits(a(6)) });
                Ok(1)
            }
            panel_fns::AUR_CLOSE_VIEWPORT => {
                self.draws.push(Draw::CloseViewport);
                Ok(0)
            }
            panel_fns::CRESGFF_CTOR => {
                // CResGFF(type, "GUI ", CResRef *): the .gui the host has, if it has one.
                let name: [u8; 16] = self.rbytes(a(2))?;
                let name = funcs::draw::resref_text(&name);
                self.write(this, &[0u8; 0xa0])?;
                self.w32(this, GFF_VTABLE)?;
                if let Some(raw) = self.host.gui(&String::from_utf8_lossy(&name)).and_then(RawGff::parse) {
                    self.gffs.insert(this, raw);
                }
                Ok(this)
            }
            panel_fns::CRES_DEMAND => Ok(u32::from(self.gffs.contains_key(&this))),
            panel_fns::CRES_RELEASE => Ok(0),
            CRESGFF_DELETE => {
                self.gffs.remove(&this);
                if a(0) & 1 != 0 {
                    self.free_heap(this);
                }
                Ok(this)
            }
            // NewCAurGUIString and the text object's constructor (funcs/aurstring.rs).
            addr::NEW_GUI_STRING => funcs::aurstring::new_gui_string(self, 0, args),
            // The text object's slots aurstring doesn't hold in the table: SetFontTexture, the
            // destructor, the drawing.
            STRING_SET_FONT => funcs::aurstring::set_font_texture(self, this, args),
            STRING_DELETE => {
                if this != 0 {
                    use funcs::aurstring::s;
                    if let Ok(t) = self.r32(this + s::TEXT) {
                        self.free_heap(t);
                    }
                    if let Ok(d) = self.r32(this + s::WIDTHS) {
                        self.free_heap(d);
                    }
                    if let Ok(d) = self.r32(this + s::LENGTHS) {
                        self.free_heap(d);
                    }
                    for i in 0..6u32 {
                        if let Ok(h) = self.r32(this + s::FONT + 4 * i) {
                            self.free_heap(h);
                        }
                    }
                    if a(0) & 1 != 0 {
                        self.free_heap(this);
                    }
                }
                Ok(this)
            }
            STRING_DRAW | STRING_DRAW_ALPHA => {
                let alpha = if f == STRING_DRAW { 1.0 } else { f32::from_bits(a(0)) };
                if let Some(string) = self.gui_string(this)? {
                    self.draws.push(Draw::Text { string, alpha });
                }
                Ok(0)
            }
            STRING_DRAW_RECT => Ok(0),
            // The font textures: a handle (CAurTexture) over the name's basic texture; a handle
            // slot assigned (no holder lists here); a release (nothing to let go); the basic
            // texture's.
            funcs::aurstring::F_TEXTURE_HANDLE => {
                let name = self.c_text(a(0))?;
                let basic = self.font_basic(&name)?;
                let handle = self.alloc(0x18)?;
                self.w32(handle, TEXTURE_VTABLE)?;
                self.w32(handle + 0x10, basic)?;
                Ok(handle)
            }
            funcs::aurstring::F_HANDLE_ASSIGN => {
                self.w32(this, a(0))?;
                Ok(this)
            }
            funcs::aurstring::F_TEXTURE_RELEASE => {
                self.free_heap(a(0));
                Ok(0)
            }
            funcs::aurstring::F_TEXTURE_FLAG => {
                let basic = self.r32(this + 0x10)?;
                if basic != 0 {
                    self.w8(basic + 0xe1, a(0) as u8)?;
                }
                Ok(0)
            }
            addr::NEW_GUI_IMAGE => {
                let at = self.alloc(8)?;
                self.w32(at, IMAGE_VTABLE)?;
                let name = self.c_text(a(0))?;
                self.images.insert(at, name);
                Ok(at)
            }
            _ if (IMAGE_METHODS..IMAGE_METHODS + 0x80).contains(&f) => self.image_method(f - IMAGE_METHODS, this, args),
            _ => Err(Stop::Unmodelled(f)),
        }
    }

    fn gff_top(&mut self, gff: u32) -> Res<Option<u32>> {
        Ok(self.gffs.contains_key(&gff).then_some(0))
    }

    fn gff_struct(&mut self, gff: u32, s: u32, label: &[u8]) -> Res<Option<u32>> {
        Ok(self.gffs.get(&gff).and_then(|g| g.field(s, label)).filter(|f| f.0 == 14).map(|f| f.1))
    }

    fn gff_list(&mut self, gff: u32, s: u32, label: &[u8]) -> Res<Option<GffList>> {
        let Some(g) = self.gffs.get(&gff) else { return Ok(None) };
        if g.field(s, label).is_none_or(|f| f.0 != 15) {
            return Ok(None);
        }
        let mut list = [0u8; 20];
        list[..4].copy_from_slice(&s.to_le_bytes());
        let n = label.len().min(16);
        list[4..4 + n].copy_from_slice(&label[..n]);
        Ok(Some(list))
    }

    fn gff_list_count(&mut self, gff: u32, list: &GffList) -> Res<u32> {
        Ok(self.gffs.get(&gff).and_then(|g| g.list(list)).map(|l| l.len() as u32).unwrap_or(0))
    }

    fn gff_list_element(&mut self, gff: u32, list: &GffList, index: u32) -> Res<Option<u32>> {
        Ok(self.gffs.get(&gff).and_then(|g| g.list(list)).and_then(|l| l.get(index as usize).copied()))
    }

    fn gff_scalar(&mut self, gff: u32, s: u32, label: &[u8], kind: u32) -> Res<Option<u32>> {
        let Some((t, v)) = self.gffs.get(&gff).and_then(|g| g.field(s, label)) else { return Ok(None) };
        if t != kind || ![BYTE, DWORD, INT, FLOAT].contains(&kind) {
            return Ok(None);
        }
        Ok(Some(if kind == BYTE { v & 0xff } else { v }))
    }

    fn gff_resref(&mut self, gff: u32, s: u32, label: &[u8]) -> Res<Option<[u8; 16]>> {
        Ok(self.gffs.get(&gff).and_then(|g| g.resref(s, label)))
    }

    fn gff_string(&mut self, gff: u32, s: u32, label: &[u8]) -> Res<Option<Vec<u8>>> {
        Ok(self.gffs.get(&gff).and_then(|g| g.string(s, label)))
    }

    fn gff_vector(&mut self, gff: u32, s: u32, label: &[u8]) -> Res<Option<[u32; 3]>> {
        Ok(self.gffs.get(&gff).and_then(|g| g.vector(s, label)))
    }

    fn exo_set(&mut self, at: u32, text: Option<&[u8]>) -> Res<()> {
        let in_scratch = (SCRATCH..SCRATCH_END).contains(&at);
        if !in_scratch {
            let old = self.r32(at)?;
            if old != 0 {
                self.free_heap(old);
            }
        }
        let text = text.unwrap_or_default();
        let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
        let text = &text[..end];
        if text.is_empty() {
            self.w32(at, 0)?;
            return self.w32(at + 4, 0);
        }
        let len = text.len() as u32 + 1;
        let buffer = if in_scratch { self.scratch(len)? } else { self.alloc(len)? };
        self.write(buffer, text)?;
        self.w8(buffer + text.len() as u32, 0)?;
        self.w32(at, buffer)?;
        self.w32(at + 4, len)
    }

    fn exo_init(&mut self, at: u32, text: &[u8]) -> Res<()> {
        let in_scratch = (SCRATCH..SCRATCH_END).contains(&at);
        let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
        let text = &text[..end];
        if text.is_empty() {
            self.w32(at, 0)?;
            return self.w32(at + 4, 0);
        }
        let len = text.len() as u32 + 1;
        let buffer = if in_scratch { self.scratch(len)? } else { self.alloc(len)? };
        self.write(buffer, text)?;
        self.w8(buffer + text.len() as u32, 0)?;
        self.w32(at, buffer)?;
        self.w32(at + 4, len)
    }

    fn exo_drop(&mut self, at: u32) -> Res<()> {
        if !(SCRATCH..SCRATCH_END).contains(&at) {
            let old = self.r32(at)?;
            if old != 0 {
                self.free_heap(old);
            }
        }
        self.w32(at, 0)?;
        self.w32(at + 4, 0)
    }

    fn tlk(&mut self, strref: u32) -> Res<Vec<u8>> {
        Ok(self.host.tlk(strref))
    }

    fn alloc(&mut self, size: u32) -> Res<u32> {
        self.alloc_heap(size)
    }

    fn scratch(&mut self, size: u32) -> Res<u32> {
        let at = Self::bump(&mut self.scratch_next, SCRATCH_END, size)?;
        self.map(at, size)?;
        // Fresh pages are zeroed; a reused range may not be.
        let zero = vec![0u8; size as usize];
        self.write(at, &zero)?;
        Ok(at)
    }
}

/// A GFF file read as CResGFF reads it: field types checked exactly, values as stored.
struct RawGff {
    data: Vec<u8>,
    structs: usize,
    struct_count: u32,
    fields: usize,
    field_count: u32,
    labels: usize,
    label_count: u32,
    field_data: usize,
    field_indices: usize,
    list_indices: usize,
}

impl RawGff {
    fn parse(data: Vec<u8>) -> Option<RawGff> {
        let word = |at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
        let mut g = RawGff {
            structs: word(8)? as usize,
            struct_count: word(12)?,
            fields: word(16)? as usize,
            field_count: word(20)?,
            labels: word(24)? as usize,
            label_count: word(28)?,
            field_data: word(32)? as usize,
            field_indices: word(40)? as usize,
            list_indices: word(48)? as usize,
            data: Vec::new(),
        };
        g.data = data;
        Some(g)
    }

    fn word(&self, at: usize) -> Option<u32> {
        self.data.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    }

    /// Struct `s`'s field `label`: (type, the field's data word).
    fn field(&self, s: u32, label: &[u8]) -> Option<(u32, u32)> {
        if s >= self.struct_count {
            return None;
        }
        let st = self.structs + 12 * s as usize;
        let (data, count) = (self.word(st + 4)?, self.word(st + 8)?);
        let indices: Vec<u32> = if count == 1 { vec![data] } else { (0..count).filter_map(|i| self.word(self.field_indices + data as usize + 4 * i as usize)).collect() };
        for fi in indices {
            if fi >= self.field_count {
                continue;
            }
            let f = self.fields + 12 * fi as usize;
            let (kind, li, value) = (self.word(f)?, self.word(f + 4)?, self.word(f + 8)?);
            if li >= self.label_count {
                continue;
            }
            let l = self.data.get(self.labels + 16 * li as usize..self.labels + 16 * li as usize + 16)?;
            let end = l.iter().position(|&b| b == 0).unwrap_or(16);
            if &l[..end] == label {
                return Some((kind, value));
            }
        }
        None
    }

    fn list(&self, list: &GffList) -> Option<Vec<u32>> {
        let s = u32::from_le_bytes(list[..4].try_into().unwrap());
        let end = list[4..].iter().position(|&b| b == 0).unwrap_or(16);
        let (kind, off) = self.field(s, &list[4..4 + end])?;
        if kind != 15 {
            return None;
        }
        let at = self.list_indices + off as usize;
        let n = self.word(at)?;
        Some((0..n).filter_map(|i| self.word(at + 4 + 4 * i as usize)).collect())
    }

    fn resref(&self, s: u32, label: &[u8]) -> Option<[u8; 16]> {
        let (kind, off) = self.field(s, label)?;
        if kind != 11 {
            return None;
        }
        let at = self.field_data + off as usize;
        let n = (*self.data.get(at)? as usize).min(16);
        let mut out = [0u8; 16];
        out[..n].copy_from_slice(self.data.get(at + 1..at + 1 + n)?);
        Some(out)
    }

    fn string(&self, s: u32, label: &[u8]) -> Option<Vec<u8>> {
        let (kind, off) = self.field(s, label)?;
        if kind != 10 {
            return None;
        }
        let at = self.field_data + off as usize;
        let n = self.word(at)? as usize;
        let text = self.data.get(at + 4..at + 4 + n)?;
        let end = text.iter().position(|&b| b == 0).unwrap_or(n);
        Some(text[..end].to_vec())
    }

    fn vector(&self, s: u32, label: &[u8]) -> Option<[u32; 3]> {
        let (kind, off) = self.field(s, label)?;
        if kind != 17 {
            return None;
        }
        let at = self.field_data + off as usize;
        Some([self.word(at)?, self.word(at + 4)?, self.word(at + 8)?])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_formats::{Install, ResType};

    const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

    /// The install's .gui files and talk table; every texture 32x32, every font 16 pixels high
    /// and 8 wide.
    struct TestHost {
        install: Install,
        tlk: tsl_formats::tlk::Tlk,
    }

    impl Host for TestHost {
        fn gui(&mut self, name: &str) -> Option<Vec<u8>> {
            self.install.bif_resource(name, ResType::from_extension("gui")?).ok().flatten()
        }
        fn tlk(&mut self, strref: u32) -> Vec<u8> {
            self.tlk.text(strref).unwrap_or_default().into_bytes()
        }
        fn texture_size(&mut self, _: &str) -> Option<(u32, u32)> {
            Some((32, 32))
        }
        fn font(&mut self, _: &str) -> Option<Font> {
            Some(Font { height: 16, advance: vec![8.0; 256] })
        }
    }

    pub const MAIN_MENU: &[(&str, Class)] = &[
        ("LB_MODULES", Class::ListBox),
        ("BTN_EXIT", Class::Button),
        ("BTN_WARP", Class::Button),
        ("LBL_3DVIEW", Class::Label),
        ("BTN_NEWGAME", Class::Button),
        ("BTN_LOADGAME", Class::Button),
        ("BTN_MOVIES", Class::Button),
        ("BTN_MUSIC", Class::Button),
        ("BTN_OPTIONS", Class::Button),
        ("LBL_NEWCONTENT", Class::Label),
        ("LBL_GAMELOGO", Class::Label),
        ("LBL_MENUBG", Class::Label),
    ];

    #[test]
    fn gui_sounds_are_heard_by_row_and_a_missing_table_is_silent() {
        let Ok(install) = Install::open(INSTALL) else { return };
        let Ok(tlk) = install.talk_table() else { return };
        let mut w = MemWorld::new(TestHost { install, tlk }, 1280, 720).expect("world");
        let m = w.manager;
        // No table loaded (the standalone default): PlayGuiSound does nothing.
        w.tcall(0x0041_22a0, m, &[0]).expect("PlayGuiSound");
        assert!(w.take_gui_sounds().is_empty());
        // Rows 0, 1, 3 have a sound, row 2 has none (an empty cell).
        w.load_gui_sounds(&[true, true, false, true]).expect("load");
        for index in [0u32, 1, 2, 3, 4, 0xff, 0x7f, 0x80] {
            w.tcall(0x0041_22a0, m, &[index]).expect("PlayGuiSound");
        }
        // 2 has no source; 4 and the rest are past the count or negative (0xff is -1, 0x80 -128).
        assert_eq!(w.take_gui_sounds(), vec![0, 1, 3]);
        assert!(w.take_gui_sounds().is_empty());
    }

    #[test]
    fn the_main_menu_builds_draws_and_hit_tests_without_the_game() {
        let Ok(install) = Install::open(INSTALL) else { return };
        let Ok(tlk) = install.talk_table() else { return };
        let mut w = MemWorld::new(TestHost { install, tlk }, 1280, 720).expect("world");
        let menu = w.build_panel("mainmenu8x6_p", MAIN_MENU).expect("main menu");
        // What CSWGuiMainMenu's constructor hides after LoadFromLayout.
        for tag in ["LB_MODULES", "BTN_WARP", "LBL_NEWCONTENT"] {
            let c = menu.control(tag).expect(tag);
            w.wbits(c + crate::obj::control::FLAGS, crate::obj::control::VISIBLE, 0).expect("flags");
        }
        let m = w.manager;
        w.tcall(0x0041_0530, m, &[menu.panel, 2, 0]).expect("AddPanel");
        w.tcall(0x0041_1170, m, &[]).expect("DetermineNeedToDraw");
        // The panel is stretched over the 1280x720 GUI.
        let e = w.rext(menu.panel + 4).expect("extent");
        assert_eq!((e.width, e.height), (1280, 720), "{e:?}");
        w.tcall(0x0040_ec90, menu.panel, &[1f32.to_bits()]).expect("Draw");
        let draws = w.take_draws();
        assert!(matches!(draws.first(), Some(Draw::Viewport { .. })));
        let texts: Vec<String> = draws.iter().filter_map(|d| if let Draw::Text { string, .. } = d { Some(String::from_utf8_lossy(&string.text).into_owned()) } else { None }).collect();
        assert!(texts.iter().any(|t| !t.is_empty()), "{texts:?}");
        // The mouse over the middle of BTN_NEWGAME makes it the hover control.
        let b = menu.control("BTN_NEWGAME").expect("new game");
        let be = w.rext(b + 4).expect("extent");
        w.tcall(0x0041_2c00, m, &[(be.left + be.width / 2) as u32, (be.top + be.height / 2) as u32]).expect("HandleMouseMove");
        assert_eq!(w.r32(m + manager::HOVER).expect("hover"), b);
    }

    struct OfflineHost;
    impl Host for OfflineHost {
        fn gui(&mut self, _: &str) -> Option<Vec<u8>> { None }
        fn tlk(&mut self, _: u32) -> Vec<u8> { Vec::new() }
        fn texture_size(&mut self, name: &str) -> Option<(u32, u32)> {
            match name {
                "edge_nonsq" => Some((32, 8)),
                "corner_sq" => Some((16, 16)),
                _ => Some((32, 32)),
            }
        }
        fn font(&mut self, _: &str) -> Option<Font> {
            Some(Font { height: 16, advance: vec![8.0; 256] })
        }
    }

    #[test]
    fn memworld_heap_reclaims_memory_under_heavy_churn() {
        let mut w = MemWorld::new(OfflineHost, 1280, 720).unwrap();
        let baseline_live = w.live_allocations();
        let baseline_pages = w.mapped_pages();

        // 1. 20,000 small alloc/delete cycles + large (>4 KB) alloc/delete cycles must keep pages bounded.
        for i in 0..20_000u32 {
            let p = w.ccall(addr::OPERATOR_NEW, &[64 + (i % 256)]).unwrap();
            w.w32(p, i).unwrap();
            w.ccall(addr::OPERATOR_DELETE, &[p]).unwrap();
        }
        for _ in 0..200 {
            let big = w.ccall(addr::OPERATOR_NEW, &[16 * 1024]).unwrap();
            w.ccall(addr::OPERATOR_DELETE, &[big]).unwrap();
        }
        assert_eq!(w.live_allocations(), baseline_live);
        assert!(w.mapped_pages() <= baseline_pages + 12, "pages leaked: {} vs baseline {}", w.mapped_pages(), baseline_pages);

        // 2. Repeated exo_set on a heap CExoString frees replaced buffers, and scratch CExoStrings never leak heap.
        let s = w.alloc(8).unwrap();
        for i in 0..5_000u32 {
            let text = format!("HUD combat log line #{i} with enough bytes to exceed 32");
            w.exo_set(s, Some(text.as_bytes())).unwrap();
            let tmp = w.scratch(8).unwrap();
            w.exo_init(tmp, text.as_bytes()).unwrap();
            w.reset_scratch();
        }
        w.exo_drop(s).unwrap();
        w.ccall(addr::OPERATOR_DELETE, &[s]).unwrap();
        assert_eq!(w.live_allocations(), baseline_live);

        // 3. GuiString create/delete cycles reclaim string text, width/length lists, and texture handles.
        for _ in 0..500 {
            let t = w.scratch(16).unwrap();
            w.write(t, b"hello world\0").unwrap();
            let f = w.scratch(20).unwrap();
            w.write(f, b"dialogfont16x16b\0").unwrap();
            let c = w.scratch(12).unwrap();
            let gs = w.ccall(addr::NEW_GUI_STRING, &[t, f, c, 1.0f32.to_bits()]).unwrap();
            w.vcall(gs, addr::gui_string::DELETE, &[1]).unwrap();
            w.reset_scratch();
        }
        // Font basics are cached once in w.basics; per-string objects must all be freed.
        let after_first = w.live_allocations();
        for _ in 0..500 {
            let t = w.scratch(16).unwrap();
            w.write(t, b"hello world\0").unwrap();
            let f = w.scratch(20).unwrap();
            w.write(f, b"dialogfont16x16b\0").unwrap();
            let c = w.scratch(12).unwrap();
            let gs = w.ccall(addr::NEW_GUI_STRING, &[t, f, c, 1.0f32.to_bits()]).unwrap();
            w.vcall(gs, addr::gui_string::DELETE, &[1]).unwrap();
            w.reset_scratch();
        }
        assert_eq!(w.live_allocations(), after_first, "GuiString delete leaked allocations");
    }

    #[test]
    fn gui_sounds_supports_more_than_127_rows_and_preserves_0xff_sentinel() {
        let mut w = MemWorld::new(OfflineHost, 1280, 720).unwrap();
        let m = w.manager;
        let mut rows = vec![false; 160];
        rows[0] = true;
        rows[128] = true;
        rows[150] = true;
        w.load_gui_sounds(&rows).unwrap();
        for idx in [0u32, 128, 150, 159, 160, 0xff] {
            w.tcall(0x0041_22a0, m, &[idx]).unwrap();
        }
        assert_eq!(w.take_gui_sounds(), vec![0, 128, 150]);
    }

    #[test]
    fn horizontal_scrollbar_hit_tests_all_five_parts() {
        use crate::obj::scrollbar;
        use crate::rect::Extent;
        let mut w = MemWorld::new(OfflineHost, 1280, 720).unwrap();
        let sb = w.new_control(Class::ScrollBar).unwrap();
        // Horizontal scrollbar: left=100, top=50, width=200, height=20.
        w.wext(sb + 4, Extent::new(100, 50, 200, 20)).unwrap();
        // Arrow size 20x20.
        w.wext(sb + scrollbar::DIR + 4, Extent::new(100, 50, 20, 20)).unwrap();
        // Border inner extent: left=120..280, top=50..70.
        w.wext(sb + scrollbar::BORDER + 4, Extent::new(120, 50, 160, 20)).unwrap();
        // Thumb at x=180..220, y=50..70.
        w.wext(sb + scrollbar::THUMB + 4, Extent::new(180, 50, 40, 20)).unwrap();

        let hit = |w: &mut MemWorld<OfflineHost>, x: i32, y: i32| {
            funcs::controls::scrollbar_hit(w, sb, &[x as u32, y as u32]).unwrap()
        };
        assert_eq!(hit(&mut w, 110, 60), 1, "left arrow");
        assert_eq!(hit(&mut w, 290, 60), 2, "right arrow");
        assert_eq!(hit(&mut w, 200, 60), 3, "thumb");
        assert_eq!(hit(&mut w, 150, 60), 4, "left track");
        assert_eq!(hit(&mut w, 250, 60), 5, "right track");
    }

    #[test]
    fn panel_draw_allows_partially_overlapping_modal_and_stretch_preserves_modals() {
        use crate::rect::Extent;
        let mut w = MemWorld::new(OfflineHost, 1280, 720).unwrap();
        let p = w.new_panel().unwrap();
        // Slightly taller than 720px screen (top = -20, height = 760): must still draw.
        w.wext(p + panel::EXTENT, Extent::new(400, -20, 480, 760)).unwrap();
        w.wbits(p + panel::FLAGS, panel::DRAWN, panel::DRAWN).unwrap();
        w.tcall(0x0040_ec90, p, &[1.0f32.to_bits()]).unwrap();
        assert!(!w.take_draws().is_empty(), "partially overlapping modal must not be culled");

        // manager_stretch_all must scale a non-fullscreen modal proportionally and only once (not double-stretch).
        let modal = w.new_panel().unwrap();
        w.wext(modal + panel::EXTENT, Extent::new(440, 260, 400, 200)).unwrap();
        let m = w.manager;
        w.tcall(funcs::manager::F_MANAGER_ADD_PANEL, m, &[modal, 1, 0]).unwrap();
        funcs::manager::manager_stretch_all(&mut w, m, &[1920, 1080]).unwrap();
        let e = w.rext(modal + panel::EXTENT).unwrap();
        assert_eq!((e.left, e.top, e.width, e.height), (660, 390, 600, 300));
    }

    #[test]
    fn ultrawide_anchor_does_not_stretch_center_straddling_controls() {
        use crate::rect::Extent;
        // 800x600 design control centered from x=200..600 (width 400) -> 3440x1440 mode 1.
        let ext = funcs::panel::control_extent(Extent::new(200, 100, 400, 50), true, Some((3440, 1440)), (800, 600), 1);
        // Preserves 4:3 width = 400 * (1440 / 600) = 960, centered around 1720 (left ~ 1240).
        assert!((ext.width - 960).abs() <= 2, "center-straddling control stretched: {ext:?}");
        assert!((ext.left + ext.width / 2 - 1720).abs() <= 2, "not centered: {ext:?}");
        // Full-width background (0..800) stays full-width (0..3440).
        let bg = funcs::panel::control_extent(Extent::new(0, 0, 800, 600), true, Some((3440, 1440)), (800, 600), 1);
        assert_eq!((bg.left, bg.width), (0, 3440));
    }

    #[test]
    fn editbox_focus_loss_preserves_new_owner_and_allows_underscore() {
        let mut w = MemWorld::new(OfflineHost, 1280, 720).unwrap();
        let eb1 = w.new_control(Class::Editbox).unwrap();
        let eb2 = w.new_control(Class::Editbox).unwrap();
        w.vcall(eb1, 0x7c, &[1]).unwrap();
        assert!(w.text_input);
        // eb2 takes focus, then eb1 loses focus: text_input and EDIT_FOCUS must stay on eb2.
        w.vcall(eb2, 0x7c, &[1]).unwrap();
        w.vcall(eb1, 0x7c, &[0]).unwrap();
        assert!(w.text_input);
        assert_eq!(w.r32(w.manager + manager::EDIT_FOCUS).unwrap(), eb2);
        // Underscore '_' is accepted, path separators '/' and unmappable Unicode > 0xff are ignored.
        funcs::slots::editbox_key_press(&mut w, eb2, &[b'A' as u32]).unwrap();
        funcs::slots::editbox_key_press(&mut w, eb2, &[b'_' as u32]).unwrap();
        funcs::slots::editbox_key_press(&mut w, eb2, &[b'/' as u32]).unwrap();
        funcs::slots::editbox_key_press(&mut w, eb2, &[0x4e2d]).unwrap(); // CJK char not in CP1252
        funcs::slots::editbox_key_press(&mut w, eb2, &[b'1' as u32]).unwrap();
        let val = w.exo_get(eb2 + crate::obj::editbox::TEXT + crate::obj::edit_text::VALUE).unwrap();
        assert_eq!(val, b"A_1");
    }

    #[test]
    fn listbox_visible_zero_unequal_last_item_and_zero_travel_drag() {
        use crate::obj::{listbox, scrollbar};
        use crate::rect::Extent;
        let mut w = MemWorld::new(OfflineHost, 1280, 720).unwrap();
        let lb = w.new_control(Class::ListBox).unwrap();
        w.w32(lb + listbox::INNER_WIDTH, 200).unwrap();
        w.w32(lb + listbox::INNER_HEIGHT, 100).unwrap();
        w.w8(lb + listbox::PADDING, 2).unwrap();
        // Add 2 unequal-height labels where the LAST item is taller (40 vs 20).
        let l0 = w.new_control(Class::Label).unwrap();
        let l1 = w.new_control(Class::Label).unwrap();
        w.wext(l0 + 4, Extent::new(0, 0, 180, 20)).unwrap();
        w.wext(l1 + 4, Extent::new(0, 0, 180, 40)).unwrap();
        w.tcall(addr::PTR_LIST_ADD, lb + listbox::ITEMS, &[l0]).unwrap();
        w.tcall(addr::PTR_LIST_ADD, lb + listbox::ITEMS, &[l1]).unwrap();
        w.wbits(lb + listbox::FLAGS, listbox::UNEQUAL | listbox::REMEASURE, listbox::UNEQUAL | listbox::REMEASURE).unwrap();
        funcs::controls::listbox_organize_unequal(&mut w, lb, &[]).unwrap();
        assert_eq!(w.ri32(lb + listbox::ITEM_HEIGHT).unwrap(), 40, "last unequal item must be measured");

        // Equal-height listbox with visible == 0 must not error with division by zero.
        w.wbits(lb + listbox::FLAGS, listbox::UNEQUAL | listbox::REMEASURE, 0).unwrap();
        w.w16(lb + listbox::VISIBLE, 0).unwrap();
        w.w32(lb + listbox::ITEM_HEIGHT, 20).unwrap();
        funcs::controls::listbox_organize(&mut w, lb, &[]).unwrap();

        // Zero-travel drag must not divide by zero or corrupt TOP.
        let panel = w.new_panel().unwrap();
        w.w32(lb + crate::obj::control::PARENT, panel).unwrap();
        let bar = lb + listbox::SCROLLBAR;
        w.wext(bar + 4, Extent::new(180, 0, 20, 100)).unwrap();
        w.wext(bar + scrollbar::BORDER + 4, Extent::new(180, 0, 20, 100)).unwrap();
        w.wext(bar + scrollbar::THUMB + 4, Extent::new(180, 0, 20, 100)).unwrap();
        w.w32(w.manager + manager::CAPTURE_KIND, 1).unwrap();
        w.wi32(lb + listbox::BAR_PART, 3).unwrap();
        w.w16(lb + listbox::TOP, 0).unwrap();
        funcs::lists::listbox_drag(&mut w, lb, &[]).unwrap();
        assert_eq!(w.r16(lb + listbox::TOP).unwrap(), 0);
    }

    #[test]
    fn border_draw_uses_edge_height_for_vertical_tiling() {
        use crate::obj::border;
        use crate::rect::Extent;
        let mut w = MemWorld::new(OfflineHost, 1280, 720).unwrap();
        let b = w.alloc(border::SIZE).unwrap();
        w.tcall(funcs::controls::F_BORDER_CTOR, b, &[]).unwrap();
        w.wext(b + 4, Extent::new(0, 0, 100, 100)).unwrap();
        let corner_name = w.scratch(16).unwrap();
        w.write(corner_name, b"corner_sq\0").unwrap();
        let edge_name = w.scratch(16).unwrap();
        w.write(edge_name, b"edge_nonsq\0").unwrap();
        let corner_img = w.ccall(addr::NEW_GUI_IMAGE, &[corner_name]).unwrap();
        let edge_img = w.ccall(addr::NEW_GUI_IMAGE, &[edge_name]).unwrap();
        w.w32(b + border::CORNER_IMAGE, corner_img).unwrap();
        w.w32(b + border::EDGE_IMAGE, edge_img).unwrap();
        w.vcall(b, 0x0c, &[1.0f32.to_bits()]).unwrap();
        let draws = w.take_draws();
        // Vertical edges (angle 90 deg) span y = 16..84 (height 68) using edge_h = 8 -> total height must be 68.
        let left_vert_sum: i32 = draws
            .iter()
            .filter_map(|d| match d {
                Draw::Buffered { name, x, h, angle, .. } if name == b"edge_nonsq" && *x == 0 && (*angle - 90.0).abs() < 1.0 => Some(*h),
                _ => None,
            })
            .sum();
        assert_eq!(left_vert_sum, 68, "vertical edge tiles must sum exactly to 68px, draws={draws:?}");
    }
}
