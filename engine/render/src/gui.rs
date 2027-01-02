//! `redemption --gui [SCREEN]`: standalone GUI screen viewer and runtime.
//! path").

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use tsl_formats::txi::Txi;
use tsl_formats::{ResType, gff::Gff, gff::Value};
use tsl_gui::mem::{Draw, Font, FontMetrics, Host, MemWorld};
use tsl_gui::obj::{control, manager};
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res};
use tsl_render::menu_music::Event as MenuEvent;
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, LoadedTexture, Resources};

use crate::gui_dialog::{self, Dialog, Node, Player, StandaloneTokens};
use crate::{gui_chargen, gui_debug, gui_hud, gui_load, gui_mainmenu, gui_menu, gui_optmain, gui_saveload, gui_scene};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

#[path = "gui_main_box.rs"]
mod main_box;

/// The mouse as the engine hands it to the GUI manager: the buttons, the wheel, the scroll bar (gui_mouse.rs).
#[path = "gui_mouse.rs"]
pub(crate) mod mouse;

const USAGE: &str = "\
usage: redemption --gui [SCREEN] [--game DIR] [--size WxH] [--screenshot OUT.png] [--mouse X,Y]
                        [--key KEY]... [--module NAME] [--dlg NAME] [--save DIR]
                        [--backdrop TEXTURE|FILE] [--steps STEP;STEP...] [--bic-out FILE] [--seed N]
                        [--saves DIR] [--debug-menus]

Draws a GUI screen using the standalone GUI framework (`tsl-gui`), fonts, and textures.
SCREEN is mainmenu (default), dialog, hud, movies, load, an in-game menu screen over --save's
simulation (equip, inventory, character, abilities, party, journal, messages, map, factions, options),
newgame (or classsel, maincg, quick, custom, portrait, attributes, skills, feats, name),
loadgame, savegame, redeemed_controls, or any .gui resource name.

--saves DIR sets the directory Load Game / Save Game read and write (default: REDEMPTION_SAVES_DIR
or per-user app data saves directory outside the game installation).
--size sets the GUI/window size (default 1280x720). --mouse / --click / --key / --steps script
interaction; --no-intro skips start-up movies; --debug-menus enables developer menus; --sound
plays GUI and voice-over audio (TSL_AUDIO_DEBUG=1 logs audio events).";

/// The GUI's draws go here: an offscreen RGBA target or the window's surface.
const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const CREATE_PANEL_FLAGS: u32 = 2;
pub(crate) const F_ADD_PANEL: u32 = 0x0041_0530;
pub(crate) const F_DETERMINE_NEED_TO_DRAW: u32 = 0x0041_1170;
pub(crate) const F_PANEL_DRAW: u32 = 0x0040_ec90;
pub(crate) const F_MOUSE_MOVE: u32 = 0x0041_2c00;
pub(crate) const F_PULSE: u32 = 0x0041_4330;
pub(crate) const F_ARROW_PULSE: u32 = 0x0042_04f0;
/// A control's HandleLMouseDown and HandleLMouseUp.
pub(crate) const V_LMOUSE_DOWN: u32 = 0x18;
pub(crate) const V_LMOUSE_UP: u32 = 0x1c;

/// A screen: its .gui and the controls its LoadFromLayout loads (tag, class), in order, and
/// what its constructor hides afterwards.
struct Screen {
    gui: String,
    controls: Vec<(String, Class)>,
    hidden: Vec<&'static str>,
}

/// CSWGuiMainMenu::LoadFromLayout's controls and what its constructor hides.
fn main_menu(dev: bool) -> Screen {
    let controls = [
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
    Screen {
        gui: "mainmenu8x6_p".into(),
        controls: controls.iter().map(|(t, c)| (t.to_string(), *c)).collect(),
        // The constructor hides the developer module list's controls; the developer switch leaves BTN_WARP (the list opens from it).
        hidden: if dev { vec!["LB_MODULES", "LBL_NEWCONTENT"] } else { vec!["LB_MODULES", "BTN_WARP", "LBL_NEWCONTENT"] },
    }
}

/// Any .gui: every control of a type the framework has, by its TAG, in file order (children
/// of controls not loaded are left out, as the screens never load them first).
fn any_screen(res: &Resources, name: &str) -> Result<Screen, String> {
    let gui = ResType::from_extension("gui").ok_or("no gui type")?;
    let data = res.resman.read(name, gui).map_err(|e| e.to_string())?.ok_or_else(|| format!("no {name}.gui"))?;
    let gff = Gff::parse(&data).map_err(|e| e.to_string())?;
    let mut controls = Vec::new();
    if let Some(Value::List(list)) = gff.root.get("CONTROLS") {
        for s in list {
            let tag = match s.get("TAG") {
                Some(Value::String(t)) => t.clone(),
                _ => continue,
            };
            let kind = s.get("CONTROLTYPE").and_then(Value::as_int).unwrap_or(0) as u32;
            let parent = s.get("Obj_ParentID").and_then(Value::as_int).unwrap_or(-1);
            if let Some(class) = Class::of_control_type(kind)
                && parent == -1
            {
                controls.push((tag, class));
            }
        }
    }
    Ok(Screen { gui: name.to_string(), controls, hidden: Vec::new() })
}

/// A font's texture and the TXI its glyphs are measured with.
type FontTexture = (Rc<LoadedTexture>, Rc<Txi>);

fn class_selection_names(app: &mut tsl_render::app_flow::App, res: &Resources) {
    /// CExoResMan::Exists by resource type (3 tga, 0xbbf tpc, 8 wav): only asked when a row is missing.
    struct Exists<'a>(&'a Resources);
    impl tsl_render::app_flow::Resources for Exists<'_> {
        fn exists(&mut self, name: &[u8], res_type: u16) -> bool {
            let ext = match res_type {
                3 => "tga",
                0xbbf => "tpc",
                8 => "wav",
                _ => return false,
            };
            self.0.read(&String::from_utf8_lossy(name), ext).ok().flatten().is_some()
        }
    }
    let table = res.read("loadscreens", "2da").ok().flatten().and_then(|d| tsl_world::c2da::C2da::load(&d).ok());
    let Some(table) = table else {
        println!("menu music: loadscreens.2da does not load: the class selection's picture and music names stay as they were");
        return;
    };
    tsl_render::menu_music::class_selection_names(app, &table, &mut Exists(res));
}

/// The renderer side the GUI asks: resources through tsl-render's resource manager.
pub(crate) struct ResHost {
    pub(crate) res: Resources,
    tlk: Option<tsl_formats::tlk::Tlk>,
    fallback_txi: HashMap<String, Option<Rc<Txi>>>,
    /// Each font's CAurFontInfo as the game's CAurFontInfo::ParseField reads its TXI (standalone:
    /// tsl-gui fontinfo.rs, through the draw world's reader), by lowercase name.
    font_infos: HashMap<String, Option<FontMetrics>>,
    files: HashMap<String, Option<Rc<LoadedTexture>>>,
    /// How many times each run-time picture was set (a renderer that uploaded an older one uploads it again).
    picture_versions: HashMap<String, u32>,
    /// The 3D scene views drawn every frame (gui_scene.rs).
    pub(crate) live: crate::gui_scene::LiveViews,
}

impl ResHost {
    /// A talk table string (decoded from Windows-1252), resolving Project Redemption custom StrRefs first
    /// and enriching the Intelligence attribute description (`0xe2`) with Critical Threat Rate scaling.
    pub(crate) fn talk_text(&self, strref: u32) -> String {
        if let Some(custom) = tsl_rules::combat::custom_feat_strref_text(strref) {
            return custom.to_string();
        }
        let text = self.tlk.as_ref().and_then(|t| t.text(strref)).unwrap_or_default();
        if (strref & 0x00ff_ffff) == tsl_render::abilities_text::STRREF_INTELLIGENCE_DESC && !text.is_empty() {
            return tsl_render::abilities_text::append_intelligence_crit_note(&text);
        }
        text
    }

    /// A talk table string as the game's bytes (Windows-1252).
    pub(crate) fn talk(&self, strref: u32) -> Vec<u8> {
        gui_dialog::bytes_of(&self.talk_text(strref))
    }

    /// A texture by name (checking runtime in-memory overrides first, then `pack/ui/<name>.tga`
    /// for Project Redemption custom UI icons like `pr_feat_brawler`), or a .tga or .tpc file by its path (a backdrop).
    pub(crate) fn texture(&mut self, name: &str) -> Option<Rc<LoadedTexture>> {
        if let Some(t) = self.files.get(name) {
            return t.clone();
        }
        if !name.contains(['/', '\\', ':']) {
            let lower = name.to_ascii_lowercase();
            if lower != name
                && let Some(t) = self.files.get(&lower)
            {
                return t.clone();
            }
            if let Some(t) = self.res.texture(name) {
                return Some(t);
            }
            if lower.starts_with("pr_")
                && lower.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && let Some(pack_dir) = tsl_render::discover_pack_dir()
            {
                let ui_tga = pack_dir.join("ui").join(format!("{lower}.tga"));
                if let Ok(data) = std::fs::read(&ui_tga)
                    && let Ok(texture) = tsl_formats::texture::Texture::parse("tga", &data)
                {
                    let has_alpha = texture.uses_alpha();
                    let rc = Rc::new(LoadedTexture { name: lower.clone(), has_alpha, alpha_mean: 1.0, texture, txi: Txi::default() });
                    self.files.insert(lower, Some(rc.clone()));
                    return Some(rc);
                }
            }
            return None;
        }
        let path = Path::new(name);
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("tga").to_ascii_lowercase();
        let t = std::fs::read(path).ok().and_then(|data| tsl_formats::texture::Texture::parse(&ext, &data).ok()).map(|texture| Rc::new(LoadedTexture { name: name.to_string(), has_alpha: false, alpha_mean: 1.0, texture, txi: Txi::default() }));
        self.files.insert(name.to_string(), t.clone());
        t
    }

    /// A picture made at run time (a 3D scene view's frame, gui_scene.rs) as a texture the GUI
    /// can name: `name` holds a ':' (so it isn't looked up in the install), `rgba` rows top
    /// first. The renderers cache textures by name and upload a name again when it was set since (a live
    /// 3D view sets the same name every frame).
    pub(crate) fn set_picture(&mut self, name: &str, width: u32, height: u32, rgba: &[u8]) {
        *self.picture_versions.entry(name.to_string()).or_default() += 1;
        let row = width as usize * 4;
        let rows: Vec<u8> = rgba.chunks_exact(row.max(1)).rev().flatten().copied().collect();
        let texture = tsl_formats::texture::Texture {
            width,
            height,
            format: tsl_formats::texture::PixelFormat::Rgba,
            layers: vec![vec![rows]],
            cube: false,
            txi: None,
            alpha_test: 0.0,
        };
        self.files.insert(name.to_string(), Some(Rc::new(LoadedTexture { name: name.to_string(), has_alpha: false, alpha_mean: 1.0, texture, txi: Txi::default() })));
    }

    /// The text of the TXI `font_texture` takes for a font: the texture's own (the TPC's, or the
    /// loose .txi beside it), else the texture pack's TPC's.
    fn font_txi_text(&mut self, name: &str) -> Option<Vec<u8>> {
        let t = self.texture(name)?;
        if glyph_cells(&t.txi).is_some() {
            if let Some(text) = &t.texture.txi {
                return Some(text.as_bytes().to_vec());
            }
            return self.res.read(name, "txi").ok().flatten();
        }
        let tpc = ResType::from_extension("tpc")?;
        let data = self.res.resman.read(&name.to_ascii_lowercase(), tpc).ok().flatten()?;
        let text = tsl_formats::texture::Texture::parse("tpc", &data).ok()?.txi?;
        glyph_cells(&Txi::parse(&text)).is_some().then(|| text.into_bytes())
    }

    pub(crate) fn texture_exists(&mut self, name: &str) -> bool {
        self.texture(name).is_some()
    }

    /// A font's texture and the TXI with its glyph cells: the texture's own, or, for a font
    /// texture without one (TSLRCM's override/dialogfont16x16b.tga has no.txi), the TXI inside
    /// the same name's TPC (the texture pack's). Which TXI the game itself uses for such a font
    /// isn't checked yet.
    fn font_texture(&mut self, name: &str) -> Option<FontTexture> {
        let t = self.texture(name)?;
        if glyph_cells(&t.txi).is_some() {
            let txi = Rc::new(t.txi.clone());
            return Some((t, txi));
        }
        let key = name.to_ascii_lowercase();
        if let Some(txi) = self.fallback_txi.get(&key) {
            return txi.clone().map(|txi| (t, txi));
        }
        let tpc = ResType::from_extension("tpc")?;
        let txi = self
            .res
            .resman
            .read(&key, tpc)
            .ok()
            .flatten()
            .and_then(|data| tsl_formats::texture::Texture::parse("tpc", &data).ok())
            .and_then(|tpc| tpc.txi.map(|text| Rc::new(Txi::parse(&text))))
            .filter(|txi| glyph_cells(txi).is_some());
        self.fallback_txi.insert(key, txi.clone());
        txi.map(|txi| (t, txi))
    }
}

/// Texture coordinates (v up), one per glyph.
type Cells = Vec<[f32; 2]>;

/// A font's glyph cells from its TXI: (upper left, lower right) in texture coordinates (v up).
fn glyph_cells(txi: &Txi) -> Option<(Cells, Cells)> {
    let list = |key: &str| -> Option<Vec<[f32; 2]>> {
        let rows = &txi.lists.iter().find(|(k, _)| k == key)?.1;
        Some(rows.iter().map(|r| [r.first().copied().unwrap_or(0.0), r.get(1).copied().unwrap_or(0.0)]).collect())
    };
    Some((list("upperleftcoords")?, list("lowerrightcoords")?))
}

fn txi_number(txi: &Txi, key: &str) -> Option<f32> {
    txi.fields.iter().rev().find(|(k, _)| k == key).and_then(|(_, v)| v.split_whitespace().next()?.parse().ok())
}

impl Host for ResHost {
    fn gui(&mut self, name: &str) -> Option<Vec<u8>> {
        self.res.read(name, "gui").ok().flatten()
    }

    fn tlk(&mut self, strref: u32) -> Vec<u8> {
        self.talk(strref)
    }

    fn texture_size(&mut self, name: &str) -> Option<(u32, u32)> {
        self.texture(name).map(|t| (t.texture.width, t.texture.height))
    }

    fn font_metrics(&mut self, name: &str) -> Option<FontMetrics> {
        let key = name.to_ascii_lowercase();
        if let Some(m) = self.font_infos.get(&key) {
            return m.clone();
        }
        let m = self.font_txi_text(&key).and_then(|text| tsl_gui::drawworld::font_metrics_from_txi(&text).ok());
        self.font_infos.insert(key, m.clone());
        m
    }

    /// The texture's numx and numy (its TXI's; 1 without), which the image Draw's inset divides
    /// the size by. When `tpc::parse` already split a flipbook into per-frame layers (`layers.len > 1`),
    /// `texture_size` already reports the single-frame `(fw, fh)`, so return `(1, 1)` to avoid double-dividing.
    fn texture_frames(&mut self, name: &str) -> (i16, i16) {
        let Some(t) = self.texture(name) else { return (1, 1) };
        if t.texture.layers.len() > 1 && !t.texture.cube {
            return (1, 1);
        }
        let n = |k: &str| txi_number(&t.txi, k).map_or(1, |v| v as i16);
        (n("numx"), n("numy"))
    }

    fn font(&mut self, name: &str) -> Option<Font> {
        let (t, txi) = self.font_texture(name)?;
        let (ul, lr) = glyph_cells(&txi)?;
        let height = (txi_number(&txi, "fontheight")? * 100.0).round() as i32;
        let spacing = txi_number(&txi, "spacingr").unwrap_or(0.0) * 100.0;
        let w = t.texture.width as f32;
        let advance = ul.iter().zip(&lr).map(|(a, b)| (b[0] - a[0]).abs() * w + spacing).collect();
        Some(Font { height, advance })
    }
}

/// A screen's controls by tag: (tag, class, address).
pub(crate) type Controls = Vec<(String, Class, u32)>;

/// What the screen is, beyond its panels.
enum Kind {
    Plain,
    Dialog(Box<Dialog>),
    /// The new game's screens (gui_chargen.rs).
    Chargen(Box<gui_chargen::Chargen>),
    /// The in-game menu over a save's simulation (gui_menu.rs).
    Menu(Box<gui_menu::Standalone>),
    /// The main menu's Load Game: the save and load screen over the main menu (gui_saveload.rs).
    SaveLoad(Box<gui_saveload::SaveLoad>),
    /// The store or container screen over a save's simulation (gui_trade.rs).
    Trade(Box<crate::gui_trade::TradeStandalone>),
    /// The pazaak screens over a save (gui_pazaak.rs).
    Pazaak(Box<crate::gui_pazaak_standalone::PazaakStandalone>),
    /// The main menu's Options: the options screens over the main menu (gui_optmain.rs).
    Options(Box<gui_optmain::MainOptions>),
    /// The game over screen (`--gui gameover`, gui_death.rs).
    Death(Box<crate::gui_death::Death>),
    /// The status summary (`--gui statussummary`, gui_summary.rs).
    Summary(Box<crate::gui_summary::StatusSummary>),
}

/// The screen running: the GUI's world and its panels.
pub struct Gui {
    pub(crate) world: MemWorld<ResHost>,
    /// The panels drawn, in order (a conversation's come from its Dialog).
    panels: Vec<u32>,
    /// Controls by tag, for what the mouse is over.
    controls: Vec<(String, Class, u32)>,
    kind: Kind,
    player: Player,
    tokens: gui_dialog::TokenTable,
    /// A texture over the whole window behind the GUI (the scene).
    backdrop: Option<String>,
    /// What a picked reply leads to (run_conversation's `next`).
    next: Option<Box<dyn FnMut(usize) -> Option<Node>>>,
    /// The conversation ended (or nothing follows the pick).
    pub(crate) done: bool,
    width: u32,
    height: u32,
    /// The saves folder the Load Game screen lists (--saves; the install's saves folder).
    saves: PathBuf,
    /// The slot the main menu's Load Game picked.
    pub(crate) loaded: Option<PathBuf>,
    /// The main menu's panels while the Load Game screen is over them.
    underneath: Vec<u32>,
    /// guisounds.2da's table is in the world's manager (--sound).
    sounds_loaded: bool,
    /// The install, and the ini the options are written to (--ini; None: kept for the session).
    game: PathBuf,
    ini: Option<PathBuf>,
    /// A message box the main menu raised (the free disk space box).
    main_box: Option<main_box::MainBox>,
    /// The Movies menu (`--gui movies`): its entries, and the movie an entry started.
    movies: Option<crate::gui_titlemovies::Menu>,
    movie: Option<String>,
    /// The legal screen (`--gui legal`): its panel and the fade's loops.
    legal: Option<(u32, crate::gui_legal::Timeline)>,
    /// A screen of the title menu over the plain panels (gui_front.rs: the Music chooser).
    front: Option<crate::gui_front::Front>,
    /// The developer switch (gui_debug.rs `switch_on`).
    dev: bool,
    /// A module the developer warp picked: the viewer ends and starts it.
    module_start: Option<String>,
    /// The main menu's developer module list while it is open.
    dev_modules: Option<(gui_debug::DevModules, gui_mainmenu::Mode)>,
    /// The main menu's gate while the plain
    /// screen is the main menu, and its controls while a screen it opened (Movies) is over it.
    pub(crate) main_menu: Option<gui_mainmenu::Gate>,
    main_controls: Vec<(String, Class, u32)>,
    /// --seed, for a new game started from the main menu (the class selection's rand seed).
    seed: u32,
    /// The GUI's own clock in milliseconds (the frames' time steps), for the double click.
    ms: u64,
    /// The last left press (its time on that clock and the mouse), the first of a possible double click.
    last_press: Option<(u64, i32, i32)>,
    /// What makes a second press a double click (double_click.rs): Windows' defaults, and the system's own settings
    /// once a window goes up (`window_double_rule`), as Windows decides WM_LBUTTONDBLCLK for the game's window.
    double_rule: crate::double_click::Rule,
    /// The display the Resolution screen chose, for the window to take (`take_display`).
    display: Option<tsl_render::overlay::DisplayChange>,
    /// Screen-space bounding rect `[left, top, width, height]` beneath `BTN_EXIT` for the animated
    /// 16-bit arcade "REDEEMED COMBAT" title logo (populated only on `mainmenu` when Redeemed Combat is ON).
    redeemed_tagline_rect: Option<[i32; 4]>,
    /// Continuous animation clock (seconds) driving the 16-bit arcade title logo gradient & glint.
    redeemed_logo_time_s: f32,
    /// Discovered or CLI-provided `redeemed_anim.toml` combat pack manifest path.
    redeemed_pack_candidate: Option<PathBuf>,
    /// Whether the user has Redeemed Combat enabled in Main Menu -> Options -> Mods.
    redeemed_combat: bool,
    /// The Co-op screen's Host from Save: the Load Game screen is up to pick the save to host from
    /// (host config, player's name).
    coop_host: Option<(crate::coop::HostConfig, String)>,
    /// The Co-op screen's Host a New Game: Character Creation is up for the host (config, name).
    coop_host_new: Option<(crate::coop::HostConfig, String)>,
    /// The Co-op screen's Guest Character button: Character Creation is up to save `guest.bic`
    /// and return right back to the Co-op screen.
    coop_guest_create: bool,
    /// The Co-op screen's Join a Game when the host has no free companion yet and the guest had no
    /// saved `guest.bic`: Character Creation is up; on Play, saves `guest.bic` and joins `address`.
    coop_join_chargen: Option<(String, String, String)>,
    /// The Co-op screen's Join a Game: host address, player's name, password, downloaded save folder,
    /// and optional guest character `.bic`.
    pub(crate) coop_join: Option<(String, String, String, PathBuf, Option<PathBuf>)>,
    /// Non-blocking startup GitHub Release update check (only active on interactive Main Menu).
    update_check: Option<crate::updater::BackgroundCheck>,
    /// User-accepted update queued to run as soon as the Main Menu window closes cleanly.
    pending_update: Option<crate::updater::UpdateOffer>,
    /// Set when the Main Menu accepted a graceful hot-reload request and must exit cleanly (`0`).
    pub(crate) hot_reload_exit: bool,
}

fn stop(e: tsl_gui::world::Stop) -> String {
    e.to_string()
}

impl Gui {
    /// The GUI's world over the install (and `module`'s archives, if any).
    pub(crate) fn world(game: &Path, module: Option<&str>, width: u32, height: u32) -> Result<MemWorld<ResHost>, String> {
        // Kick off background 3D scene GPU warmup immediately so WGSL shader compilation overlaps
        // with chitin.key / texture-pack / dialog.tlk / GUI layout loading!
        let mut live = crate::gui_scene::LiveViews::default();
        live.warm_up();
        let res = Resources::new(game, module, DEFAULT_TEXTURE_PACK).map_err(|e| e.to_string())?;
        // Read dialog.tlk directly instead of calling Install::open (which re-parsed chitin.key + all BIFs!).
        let tlk = std::fs::read(game.join("dialog.tlk"))
            .or_else(|_| std::fs::read(game.join("DIALOG.TLK")))
            .ok()
            .and_then(|bytes| tsl_formats::tlk::Tlk::parse(bytes).ok());
        MemWorld::new(ResHost { res, tlk, fallback_txi: HashMap::new(), font_infos: HashMap::new(), files: HashMap::new(), picture_versions: HashMap::new(), live }, width as i16, height as i16).map_err(stop)
    }

    fn with(world: MemWorld<ResHost>, panels: Vec<u32>, controls: Vec<(String, Class, u32)>, kind: Kind, width: u32, height: u32) -> Gui {
        let mut world = world;
        let tokens = gui_dialog::token_table(&mut world.host);
        // The GUI sounds' table (LoadGuiSounds), when --sound has the sound open.
        let sounds_loaded = match crate::ui_audio::with(|a| a.gui_rows()) {
            Some(rows) => world.load_gui_sounds(&rows).is_ok(),
            None => false,
        };
        Gui { world, panels, controls, kind, player: Player::default(), tokens, backdrop: None, next: None, done: false, width, height, saves: PathBuf::new(), loaded: None, underneath: Vec::new(), sounds_loaded, game: PathBuf::new(), ini: None, main_box: None, movies: None, movie: None, legal: None, front: None, dev: false, module_start: None, dev_modules: None, main_menu: None, main_controls: Vec::new(), seed: 1, ms: 0, last_press: None, double_rule: crate::double_click::DEFAULT, display: None, redeemed_tagline_rect: None, redeemed_logo_time_s: 0.0, redeemed_pack_candidate: None, redeemed_combat: false, coop_host: None, coop_host_new: None, coop_guest_create: false, coop_join_chargen: None, coop_join: None, update_check: None, pending_update: None, hot_reload_exit: false }
    }

    /// A screen of one panel, loaded like `layout`, added to the manager.
    fn plain(mut world: MemWorld<ResHost>, layout: Screen, width: u32, height: u32) -> Result<Gui, String> {
        let controls: Vec<(&str, Class)> = layout.controls.iter().map(|(t, c)| (t.as_str(), *c)).collect();
        let built = world.build_panel(&layout.gui, &controls).map_err(stop)?;
        for tag in &layout.hidden {
            if let Some(c) = built.control(tag) {
                world.wbits(c + control::FLAGS, control::VISIBLE, 0).map_err(stop)?;
            }
        }
        let m = world.manager;
        world.tcall(F_ADD_PANEL, m, &[built.panel, CREATE_PANEL_FLAGS, 0]).map_err(stop)?;
        world.reset_scratch();
        Ok(Gui::with(world, vec![built.panel], built.controls, Kind::Plain, width, height))
    }

    fn new(args: &Args) -> Result<Gui, String> {
        let (game, width, height) = (args.game.as_path(), args.width, args.height);
        // The developer switch: the flag, TSL_DEBUG_MENUS=1, or [Game Options] DebugMenus in the ini read (--ini, else the install's).
        let ini_text = match &args.ini {
            Some(f) => std::fs::read_to_string(f).unwrap_or_default(),
            None => crate::gui_titlemusic::ini_text(game),
        };
        let dev = gui_debug::switch_on(args.debug_menus, &ini_text);
        let mut gui = match args.screen.as_deref() {
            Some("dialog") => {
                let module = args.module.as_deref().unwrap_or("101per");
                let mut gui = Gui::dialog_in(game, Some(module), width, height, Player::default())?;
                let dlg = args.dlg.as_deref().unwrap_or("101atton");
                let mut walk = DlgWalk::load(&mut gui.world.host, dlg)?;
                let first = walk.first().ok_or_else(|| format!("{dlg}.dlg has no starting entry"))?;
                gui.next = Some(Box::new(move |i| walk.pick(i)));
                gui.show_node(&first).map_err(stop)?;
                gui
            }
            // The computer terminal's window (gui_computer.rs) over a DLG: `--gui computer --dlg 200_info_term`.
            Some("computer") => {
                let module = args.module.as_deref().unwrap_or("101per");
                let mut gui = Gui::dialog_in(game, Some(module), width, height, Player::default())?;
                if let Kind::Dialog(d) = &mut gui.kind {
                    d.detach(&mut gui.world).map_err(stop)?;
                    d.set_computer(&mut gui.world, true).map_err(stop)?;
                    d.attach(&mut gui.world).map_err(stop)?;
                    // UpdateSkills as a first-level player reads them: no ranks, no spikes, no parts.
                    d.set_skills(crate::gui_computer::Skills::default());
                }
                let dlg = args.dlg.as_deref().unwrap_or("200_info_term");
                let mut walk = DlgWalk::load(&mut gui.world.host, dlg)?;
                let first = walk.first().ok_or_else(|| format!("{dlg}.dlg has no starting entry"))?;
                gui.next = Some(Box::new(move |i| walk.pick(i)));
                gui.show_node(&first).map_err(stop)?;
                gui
            }
            Some("hud") => {
                let mut world = Gui::world(game, args.module.as_deref(), width, height)?;
                let party = match &args.save {
                    Some(save) => gui_hud::party_of(save).ok_or_else(|| format!("no savenfo.res in {}", save.display()))?,
                    None => gui_hud::PARTY.iter().map(|p| p.to_string()).collect(),
                };
                let (panels, controls) = gui_hud::build(&mut world, &party).map_err(stop)?;
                Gui::with(world, panels, controls, Kind::Plain, width, height)
            }
            Some("load" | "loadscreen") => {
                let module = args.module.as_deref().unwrap_or("203tel");
                let mut world = Gui::world(game, None, width, height)?;
                let (panels, controls) = gui_load::build_with(&mut world, module, Some(crate::loadbar::MODULE_CHANGE), 30).map_err(stop)?;
                Gui::with(world, panels, controls, Kind::Plain, width, height)
            }
            Some("loadready") => {
                let module = args.module.as_deref().unwrap_or("203tel");
                let mut world = Gui::world(game, None, width, height)?;
                let (panels, controls) = gui_load::build_with(&mut world, module, Some(crate::loadbar::MODULE_CHANGE), 100).map_err(stop)?;
                gui_load::set_loading_label(&mut world, &controls, gui_load::CONTINUE_PROMPT).map_err(stop)?;
                Gui::with(world, panels, controls, Kind::Plain, width, height)
            }
            // The title menu's Music screen (CSWGuiTitleMusic, titlemusic_p), over the install's ini.
            Some("titlemusic" | "music") => {
                let mut world = Gui::world(game, None, width, height)?;
                let m = crate::gui_titlemusic::Screen::build(&mut world, &crate::gui_titlemusic::ini_text(game)).map_err(stop)?;
                let mut gui = Gui::with(world, Vec::new(), Vec::new(), Kind::Plain, width, height);
                gui.front = Some(crate::gui_front::Front::Music(Box::new(m)));
                gui.front_log();
                gui
            }
            // The rolling credits (CSWGuiInGameCredits, credits_p); TSL_CREDITS_MUSIC names the music.
            Some("credits") => {
                let mut world = Gui::world(game, None, width, height)?;
                let music = std::env::var("TSL_CREDITS_MUSIC").unwrap_or_default();
                let c = crate::gui_credits::Screen::build(&mut world, &music).map_err(stop)?;
                let mut gui = Gui::with(world, Vec::new(), Vec::new(), Kind::Plain, width, height);
                gui.front = Some(crate::gui_front::Front::Credits(Box::new(c)));
                gui.front_log();
                gui
            }
            // The demo screen (CSWDemoScreen, demo_p) as ShowDemoScreen puts it up: `demo[:TEXTURE[:MS[:STRREF[:X[:Y]]]]]`.
            Some(name) if name == "demo" || name.starts_with("demo:") => {
                let mut world = Gui::world(game, None, width, height)?;
                let d = crate::gui_demo::of_spec(&mut world, name).map_err(stop)?;
                let m = world.manager;
                world.tcall(F_ADD_PANEL, m, &[d.p.panel, 3, 1]).map_err(stop)?;
                world.reset_scratch();
                println!("demo: {name}");
                Gui::with(world, vec![d.p.panel], d.p.controls.clone(), Kind::Plain, width, height)
            }
            Some("legal") => {
                let mut world = Gui::world(game, None, width, height)?;
                let p = crate::gui_legal::build(&mut world).map_err(stop)?;
                let mut gui = Gui::with(world, vec![p], Vec::new(), Kind::Plain, width, height);
                gui.legal = Some((p, crate::gui_legal::Timeline::default()));
                gui
            }
            // The pad's help overlay: `--gui padhelp` (the Xbox diagram) or `padhelp:ps` (the PlayStation one).
            Some(name) if name == "padhelp" || name.starts_with("padhelp:") => {
                let mut world = Gui::world(game, None, width, height)?;
                let (p, _) = crate::gui_pad::build_help(&mut world, name.ends_with(":ps"), "english").map_err(stop)?;
                Gui::with(world, vec![p], Vec::new(), Kind::Plain, width, height)
            }
            // Aspyr's custom-button panel: `--gui padmenu[:ROW[:COLUMN]]`, the party row's column lit.
            Some(name) if name == "padmenu" || name.starts_with("padmenu:") => {
                let mut world = Gui::world(game, None, width, height)?;
                let mut it = name.split(':').skip(1).map(|v| v.parse::<i32>().unwrap_or(0));
                let state = tsl_render::gamepad_menu::PadPanel { sel: it.next().unwrap_or(0), party: it.next().unwrap_or(0), party_max: 2, paused_before: false, can_stealth: true };
                let text = std::fs::read(game.join("override").join("gamepad.txt")).ok();
                let strings = tsl_render::gamepad_text::Strings::load(text.as_deref(), tsl_render::gamepad_text::GAMEPAD_STRIDE);
                let labels: Vec<Vec<u8>> = (0..8).map(|i| strings.text("english", i).to_vec()).collect();
                let portraits: Vec<String> = match &args.save {
                    Some(save) => gui_hud::party_of(save).ok_or_else(|| format!("no savenfo.res in {}", save.display()))?,
                    None => gui_hud::PARTY.iter().map(|p| p.to_string()).collect(),
                };
                let p = crate::gui_pad::build_panel(&mut world, &state, false, [true, true, true], &portraits, &labels).map_err(stop)?;
                Gui::with(world, vec![p], Vec::new(), Kind::Plain, width, height)
            }
            // The game over screen (CSWGuiDeathDisplay): the panel added as does, centred by OnPanelAdded.
            Some("gameover" | "death") => {
                let mut world = Gui::world(game, None, width, height)?;
                let mut d = crate::gui_death::Death::new(&mut world).map_err(stop)?;
                let m = world.manager;
                world.tcall(F_ADD_PANEL, m, &[d.p.panel, 1, 1]).map_err(stop)?;
                world.reset_scratch();
                d.added(&mut world).map_err(stop)?;
                let controls = d.p.controls.clone();
                Gui::with(world, Vec::new(), controls, Kind::Death(Box::new(d)), width, height)
            }
            // The pause overlay (CSWGuiInGamePause): `pause` is the plain "PAUSED", `pauseN` the timing panel's kind N
            // `pauseswoop` the swoop race's.
            Some(name) if name.starts_with("pause") => {
                let mut world = Gui::world(game, None, width, height)?;
                let mut p = crate::gui_pause::Pause::new(&mut world).map_err(stop)?;
                let rest = &name["pause".len()..];
                p.set_kind(&mut world, rest.parse().unwrap_or(0)).map_err(stop)?;
                let m = world.manager;
                world.tcall(F_ADD_PANEL, m, &[p.p.panel, 1, 1]).map_err(stop)?;
                world.reset_scratch();
                if rest == "swoop" {
                    p.added(&mut world, Some(crate::gui_pause::SWOOP_RACE)).map_err(stop)?;
                } else {
                    p.added(&mut world, None).map_err(stop)?;
                }
                let controls = p.p.controls.clone();
                Gui::with(world, vec![p.p.panel], controls, Kind::Plain, width, height)
            }
            // The bark bubble (CSWGuiBarkBubble) over no object, with a line of the game's own text (strref 0x9633 stands
            // in for a bark), laid out as SetBark does and added on layer 4 as ShowBarkBubble's resume does.
            Some("bark") => {
                let mut world = Gui::world(game, None, width, height)?;
                let mut b = crate::gui_bark::BarkPanel::new(&mut world).map_err(stop)?;
                let line = crate::menu_data::gui_string(&world.host, 0x9633);
                b.set_bark(&mut world, &line, crate::gui_bark::NONE, 0, None).map_err(stop)?;
                let m = world.manager;
                world.tcall(F_ADD_PANEL, m, &[b.p.panel, 4, 1]).map_err(stop)?;
                world.reset_scratch();
                let controls = b.p.controls.clone();
                Gui::with(world, vec![b.p.panel], controls, Kind::Plain, width, height)
            }
            // The status summary (CSWGuiStatusSummary) over a sample of what a stretch of play adds up
            // to: the panel added (ShowStatusSummary's AddPanel) and OnPanelAdded run.
            Some("statussummary" | "summary") => {
                use crate::gui_summary::{Ctx, HostTexts, StatusSummary, event};
                let mut world = Gui::world(game, None, width, height)?;
                let mut st = StatusSummary::new(&mut world).map_err(stop)?;
                for (kind, value) in [(event::JOURNAL, 0), (event::CREDITS, 250), (event::XP, 1200), (event::STEALTH_XP, 100), (event::LIGHT_SIDE, 3), (event::DARK_SIDE, (-1i32) as u32), (event::INFLUENCE_GAINED, 0), (event::INFLUENCE_GAINED, 3), (event::FP_GAINED, 2)] {
                    st.data.add_event(kind, value);
                }
                let m = world.manager;
                world.tcall(F_ADD_PANEL, m, &[st.p.panel, 1, 1]).map_err(stop)?;
                world.reset_scratch();
                let player = Player::default();
                let table = gui_dialog::token_table(&mut world.host);
                let rows = st.settle(&mut HostTexts { host: &mut world.host, player: &player, table: &table });
                let effects = st.added(&mut world, rows, &Ctx::default()).map_err(stop)?;
                for line in st.log.drain(..) {
                    println!("{line}");
                }
                println!("statussummary: {effects:?}");
                let controls = st.p.controls.clone();
                Gui::with(world, Vec::new(), controls, Kind::Summary(Box::new(st)), width, height)
            }
            // The tutorial message box (CSWGuiMessageBox with the datapad flag, datapad_p) over the death
            // screen's message 0xa5fb (the only box text the screens of this package raise).
            Some("datapad" | "tutorialbox") => {
                let mut world = Gui::world(game, None, width, height)?;
                let text = world.host.talk(0xa5fb);
                let (panel, ok, cancel) = gui_chargen::build_datapad_box(&mut world, &text, false).map_err(stop)?;
                let m = world.manager;
                world.tcall(F_ADD_PANEL, m, &[panel, 1, 1]).map_err(stop)?;
                world.reset_scratch();
                gui_chargen::datapad_added(&mut world, panel).map_err(stop)?;
                let controls = vec![("BTN_OK".to_string(), Class::Button, ok), ("BTN_CANCEL".to_string(), Class::Button, cancel)];
                Gui::with(world, vec![panel], controls, Kind::Plain, width, height)
            }
            Some("movies" | "titlemovies") => {
                let mut world = Gui::world(game, None, width, height)?;
                // The shown bits: the install's ini, or TSL_MOVIES_INI's file (a test copy), read only.
                let options = match std::env::var_os("TSL_MOVIES_INI") {
                    Some(f) => std::fs::read_to_string(&f).map(|t| crate::movie_ini::MovieOptions::from_text(&t)).map_err(|e| format!("TSL_MOVIES_INI: {e}"))?,
                    None => crate::movie_ini::MovieOptions::load(game),
                };
                let (panels, controls, menu) = crate::gui_titlemovies::build(&mut world, game, &options).map_err(stop)?;
                let mut gui = Gui::with(world, panels, controls, Kind::Plain, width, height);
                gui.movies = Some(menu);
                gui
            }
            // The developer debug menus (gui_debug.rs), behind the developer switch.
            Some(name) if dev && gui_debug::screen_named(name).is_some() => {
                let start = gui_debug::screen_named(name).unwrap_or(gui_debug::Start::CreateItem);
                let mut world = Gui::world(game, None, width, height)?;
                let s = gui_debug::Screen::build(&mut world, game, start).map_err(stop)?;
                let mut gui = Gui::with(world, Vec::new(), Vec::new(), Kind::Plain, width, height);
                gui.front = Some(crate::gui_front::Front::Debug(Box::new(s)));
                gui.front_log();
                gui
            }
            None | Some("mainmenu" | "optionsmain") => {
                let mut gui = Gui::plain(Gui::world(game, None, width, height)?, main_menu(dev), width, height)?;
                gui.main_menu_scene(game);
                gui.main_menu = Some(gui_mainmenu::Gate::default());
                gui.seed = args.seed;
                // DisplayMainMenu starts the menu music (menu_music.rs; with --sound only).
                crate::ui_audio::menu_event(MenuEvent::DisplayMainMenu);
                gui
            }
            Some(name) if gui_chargen::screen_named(name).is_some() => {
                let mut world = Gui::world(game, None, width, height)?;
                let mut c = gui_chargen::Chargen::new(&mut world, args.seed)?;
                for step in gui_chargen::screen_named(name).unwrap_or_default() {
                    c.press_tag(&mut world, step)?;
                }
                let controls = c.controls();
                Gui::with(world, Vec::new(), controls, Kind::Chargen(Box::new(c)), width, height)
            }
            // The level up over a save (gui_levelup.rs): `levelup` the player, `levelup:TAG` a
            // party member.
            Some(name) if name == "levelup" || name.starts_with("levelup:") || name.starts_with("levelup@") => {
                let save = args.save.as_deref().ok_or("--gui levelup needs --save DIR")?;
                let module = tsl_formats::save::Save::open(save).ok().and_then(|s| s.info.map(|i| i.last_module.to_ascii_lowercase()));
                let mut world = Gui::world(game, module.as_deref(), width, height)?;
                let rest = name.strip_prefix("levelup").unwrap_or("");
                let c = gui_chargen::levelup::standalone(&mut world, game, save, rest.strip_prefix(':').or(Some(rest).filter(|r| !r.is_empty())))?;
                let controls = c.controls();
                Gui::with(world, Vec::new(), controls, Kind::Chargen(Box::new(c)), width, height)
            }
            Some(name @ ("loadgame" | "savegame")) => {
                // The in-game menu's Load Game or Save Game over --save's simulation.
                let save = args.save.as_deref().ok_or_else(|| format!("--gui {name} needs --save DIR (the player the screen lists saves for)"))?;
                let module = tsl_formats::save::Save::open(save).ok().and_then(|s| s.info.map(|i| i.last_module.to_ascii_lowercase()));
                let mut world = Gui::world(game, module.as_deref(), width, height)?;
                let mut menu = gui_menu::Standalone::open(&mut world, game, save, gui_menu::ScreenId::Options, false)?;
                menu.menu.saves = args.saves.clone().unwrap_or_else(crate::default_user_saves_dir);
                menu.open_saveload(&mut world, name == "savegame")?;
                Gui::with(world, Vec::new(), Vec::new(), Kind::Menu(Box::new(menu)), width, height)
            }
            // The store and the container window over a save's area (gui_trade.rs): `store[:TAG]`,
            // `container[:TAG]` (a placeable's tag).
            Some(name) if name == "store" || name == "container" || name.starts_with("store:") || name.starts_with("container:") || name == "upgrade" || name.starts_with("upgrade:") || name == "createitem" || name == "chemical" || name == "swoopupgrade" || name == "galaxy" || name.starts_with("galaxy:") || name == "scriptparty" || name.starts_with("scriptparty:") => {
                let save = args.save.as_deref().ok_or_else(|| format!("--gui {name} needs --save DIR (the save's area and party)"))?;
                let module = tsl_formats::save::Save::open(save).ok().and_then(|s| s.info.map(|i| i.last_module.to_ascii_lowercase()));
                let mut world = Gui::world(game, module.as_deref(), width, height)?;
                let (kind, tag) = match name.split_once(':') {
                    Some((k, t)) => (k, Some(t)),
                    None => (name, None),
                };
                let t = crate::gui_trade::TradeStandalone::open(&mut world, game, save, kind, tag)?;
                Gui::with(world, Vec::new(), Vec::new(), Kind::Trade(Box::new(t)), width, height)
            }
            // The pazaak screens (gui_pazaak.rs): `pazaak[:DECK[:WAGER]]`, PlayPazaak called through the script host.
            Some(name) if name == "pazaak" || name.starts_with("pazaak:") => {
                let save = args.save.as_deref().ok_or_else(|| format!("--gui {name} needs --save DIR (the party's cards and credits)"))?;
                let module = tsl_formats::save::Save::open(save).ok().and_then(|s| s.info.map(|i| i.last_module.to_ascii_lowercase()));
                let mut world = Gui::world(game, module.as_deref(), width, height)?;
                let p = crate::gui_pazaak_standalone::PazaakStandalone::open(&mut world, game, save, name.split_once(':').map(|x| x.1))?;
                Gui::with(world, Vec::new(), Vec::new(), Kind::Pazaak(Box::new(p)), width, height)
            }
            Some(name) if gui_menu::ScreenId::named_view(name).is_some() => {
                let (screen, messages) = gui_menu::ScreenId::named_view(name).ok_or("no screen")?;
                let save = args.save.as_deref().ok_or_else(|| format!("--gui {name} needs --save DIR (the screens show a saved game's party)"))?;
                let module = tsl_formats::save::Save::open(save).ok().and_then(|s| s.info.map(|i| i.last_module.to_ascii_lowercase()));
                let mut world = Gui::world(game, module.as_deref(), width, height)?;
                let mut menu = gui_menu::Standalone::open(&mut world, game, save, screen, messages)?;
                // The options screens: read from (and written to) --ini's file, else the install's, read only.
                let file = args.ini.clone().unwrap_or_else(|| game.join("swkotor2.ini"));
                menu.menu.options = crate::client_options::ClientOptions::load(&file);
                menu.menu.ini = args.ini.clone();
                Gui::with(world, Vec::new(), Vec::new(), Kind::Menu(Box::new(menu)), width, height)
            }
            Some(name) => {
                let world = Gui::world(game, args.module.as_deref(), width, height)?;
                let layout = any_screen(&world.host.res, name)?;
                Gui::plain(world, layout, width, height)?
            }
        };
        gui.dev = dev;
        gui.backdrop = args.backdrop.clone();
        gui.saves = args.saves.clone().unwrap_or_else(crate::default_user_saves_dir);
        gui.game = game.to_path_buf();
        gui.ini = args.ini.clone();
        gui.redeemed_pack_candidate = crate::client_options::discover_redeemed_pack(args.redeemed_pack.as_deref());
        let saved_redeemed = crate::client_options::load_redeemed_combat_pref(args.ini.as_deref());
        gui.redeemed_combat = match saved_redeemed {
            Some(v) => v && gui.redeemed_pack_candidate.is_some(),
            None => args.redeemed_pack.is_some() && gui.redeemed_pack_candidate.is_some(),
        };
        if gui.main_menu.is_some() {
            // The main menu's Co-op button (coop_menu.rs), between Load Game and Movies.
            if let Some(&panel) = gui.panels.first() {
                match crate::coop_menu::add_main_menu_button(&mut gui.world, panel, &mut gui.controls) {
                    Ok(Some(_)) => println!("mainmenu: the Co-op button added under Load Game"),
                    Ok(None) => println!("mainmenu: no Load Game or Movies button to put Co-op between"),
                    Err(e) => eprintln!("mainmenu: the Co-op button: {e}"),
                }
            }
            gui.apply_redeemed_tagline();
        }
        // The main menu made: the constructor's tail and OnPanelAdded (gui_main_box.rs).
        if gui.main_menu.is_some() {
            gui.main_menu_started();
        }
        if args.screen.as_deref() == Some("optionsmain") {
            gui.open_options().map_err(stop)?;
        }
        Ok(gui)
    }

    /// The conversation window alone (run_conversation's).
    pub(crate) fn dialog(game: &Path, width: u32, height: u32, player: Player) -> Result<Gui, String> {
        Gui::dialog_in(game, None, width, height, player)
    }

    fn dialog_in(game: &Path, module: Option<&str>, width: u32, height: u32, player: Player) -> Result<Gui, String> {
        let mut world = Gui::world(game, module, width, height)?;
        let d = Dialog::new(&mut world).map_err(stop)?;
        let mut controls = vec![("LB_REPLIES".to_string(), Class::ListBox, d.list), ("LBL_MESSAGE".to_string(), Class::Label, d.message)];
        for (i, &l) in d.labels.iter().enumerate() {
            controls.push((format!("reply {}", i + 1), Class::Label, l));
        }
        controls.push(("DialogTop label".to_string(), Class::Label, d.top_label));
        let mut gui = Gui::with(world, Vec::new(), controls, Kind::Dialog(Box::new(d)), width, height);
        gui.player = player;
        Ok(gui)
    }

    /// A conversation node up: its texts with the talk table's tokens substituted (ParseStr),
    /// then the replies, or the line alone as a message when no reply has text.
    pub fn show_node(&mut self, node: &Node) -> Res<()> {
        let (entry, replies) = {
            let host = &self.world.host;
            let talk = |s: u32| host.talk(s);
            let mut tokens = StandaloneTokens { player: &self.player, table: &self.tokens, tlk: &talk };
            let entry = gui_dialog::substitute(&gui_dialog::bytes_of(&node.entry), &mut tokens);
            let replies: Vec<Vec<u8>> = node.replies.iter().map(|r| gui_dialog::substitute(&gui_dialog::bytes_of(r), &mut tokens)).collect();
            (entry, replies)
        };
        // The line's voice-over: the previous line's stops, this one's starts.
        crate::ui_audio::with(|a| {
            if node.voice.is_empty() {
                a.voice_stop();
            } else {
                a.voice_start(&node.voice);
            }
        });
        let Kind::Dialog(d) = &mut self.kind else { return Ok(()) };
        if replies.iter().all(Vec::is_empty) { d.show_message(&mut self.world, &entry) } else { d.show_replies(&mut self.world, &entry, &replies) }
    }

    /// A reply was picked: the next node, or the end.
    fn pick(&mut self, i: usize) -> Res<()> {
        println!("picked reply {}", i + 1);
        match self.next.as_mut().and_then(|next| next(i)) {
            Some(node) => self.show_node(&node),
            None => {
                self.done = true;
                Ok(())
            }
        }
    }

    /// The panels to draw, in order.
    fn drawn(&self) -> Vec<u32> {
        match &self.kind {
            Kind::Dialog(d) => d.panels(),
            Kind::Chargen(c) => c.panels(),
            Kind::Menu(m) => m.menu.panels(),
            Kind::Trade(t) => t.trade.panels(),
            Kind::Pazaak(p) => p.ui.panels(),
            // A load screen that found no saves is gone: its box over the main menu.
            Kind::SaveLoad(s) if s.no_saves() => self.underneath.iter().copied().chain(s.panels()).collect(),
            Kind::SaveLoad(s) => s.panels(),
            Kind::Options(o) => o.panels(),
            Kind::Death(d) => vec![d.p.panel],
            Kind::Summary(s) => vec![s.p.panel],
            Kind::Plain => match &self.front {
                Some(f) => f.panels(),
                None => self.panels.clone(),
            },
        }
    }

    /// The GUI sounds the screen made since the last frame (PlayGuiSound), played; the table
    /// loaded the first time the sound is open.
    fn sounds(&mut self, dt: f32) {
        if !self.sounds_loaded
            && let Some(rows) = crate::ui_audio::with(|a| a.gui_rows())
        {
            self.sounds_loaded = true;
            if let Err(e) = self.world.load_gui_sounds(&rows) {
                eprintln!("gui sounds: {e}");
            }
        }
        for row in self.world.take_gui_sounds() {
            crate::ui_audio::with(|a| a.gui_sound(row));
        }
        crate::ui_audio::with(|a| a.frame(dt));
    }

    /// One frame of the GUI: the pulses advanced, what to draw decided, the panels drawn.
    fn frame(&mut self, dt: f32) -> Res<Vec<Draw>> {
        self.ms += (f64::from(dt) * 1000.0) as u64;
        self.redeemed_logo_time_s += dt.max(0.0);
        self.sounds(dt);
        // CSWGuiMainMenu::virtual method after the panel's Draw: the gate's counter, then the flag and the HD0
        // groups.
        // (Not while the new game's screens are up: New Game took the menu down, and nothing draws it.)
        if let Some(g) = self.main_menu.as_mut()
            && !g.removing
            && !matches!(self.kind, Kind::Chargen(_))
        {
            let was = g.ready;
            let cached = g.draw();
            if g.ready && !was {
                println!("mainmenu: the buttons answer from this Draw on");
            }
            if let Some(gui_mainmenu::GateEffect::Cache(group)) = cached {
                println!("mainmenu: {group} cached by the engine here (cached={})", g.cached);
            }
        }
        if let Some((p, t)) = self.legal.as_mut() {
            // loops: the frame's milliseconds into the fade, the alpha to the panel.
            let live = t.advance(f64::from(dt) * 1000.0);
            crate::gui_legal::set_alpha(&mut self.world, *p, t.alpha)?;
            if !live {
                println!("legal: over");
                self.done = true;
            }
        }
        if let Some(f) = self.front.as_mut() {
            f.frame(&mut self.world, dt)?;
            self.front_log();
        }
        if let Kind::Death(d) = &mut self.kind {
            d.frame(&mut self.world, dt)?;
        }
        if let Kind::Menu(m) = &mut self.kind {
            m.frame(&mut self.world)?;
            self.done = !m.menu.is_open();
        }
        if let Kind::Trade(t) = &mut self.kind {
            t.frame(&mut self.world, dt)?;
            if t.trade.take_malachor_echo_event() {
                println!("gui: Malachor V Force Echo event triggered (launch via --play to run Bink32 flashback + interactive bridge cutscene)");
            }
            self.done = !t.trade.is_open();
        }
        if let Kind::Pazaak(p) = &mut self.kind {
            p.frame(&mut self.world, dt)?;
            self.done = !p.ui.is_open();
        }
        if let Kind::SaveLoad(s) = &mut self.kind {
            s.frame(&mut self.world)?;
            for line in s.log.drain(..) {
                println!("{line}");
            }
        }
        if let Kind::Options(o) = &mut self.kind {
            o.frame(&mut self.world)?;
        }
        self.options_done()?;
        if let Some(offer) = crate::updater::take_pending_manual_update() {
            self.pending_update = Some(offer);
            self.done = true;
        }
        if self.pending_update.is_none()
            && self.main_menu.as_ref().is_some_and(|g| g.ready && !g.removing)
            && matches!(self.kind, Kind::Plain)
            && self.front.is_none()
            && self.movies.is_none()
            && self.dev_modules.is_none()
            && let Some(result) = self.update_check.as_mut().and_then(crate::updater::BackgroundCheck::poll)
        {
            self.update_check = None;
            match result {
                Ok(crate::updater::CheckOutcome::UpToDate { local_version, latest_tag }) => {
                    println!("updater: up to date (installed v{}, latest {latest_tag})", local_version.trim_start_matches(['v', 'V']));
                }
                Ok(crate::updater::CheckOutcome::Available(offer)) => {
                    if crate::updater::is_release_declined(&offer) {
                        println!("updater: {} available (previously declined by user)", offer.remote_tag);
                    } else {
                        println!("updater: {} available (installed v{})", offer.remote_tag, offer.local_version.trim_start_matches(['v', 'V']));
                        if crate::updater::prompt_user_for_update(&offer) {
                            self.pending_update = Some(offer);
                            self.done = true;
                        } else {
                            crate::updater::record_declined(&offer);
                        }
                    }
                }
                Err(e) => {
                    println!("updater: background check skipped ({e})");
                }
            }
        }
        // The new game's per-frame step (the class selection's growing buttons).
        if let Kind::Chargen(c) = &mut self.kind {
            c.frame(&mut self.world, dt)?;
        }
        let panels = self.drawn();
        // CSWGui3DSceneView::Draw of every 3D view on a drawn panel: its scene animated by the frame.
        gui_scene::frame(&mut self.world, &panels, dt);
        let w = &mut self.world;
        w.ccall(F_PULSE, &[dt.to_bits()])?;
        w.ccall(F_ARROW_PULSE, &[dt.to_bits()])?;
        let m = w.manager;
        w.tcall(F_DETERMINE_NEED_TO_DRAW, m, &[])?;
        let mut draws = Vec::new();
        for p in panels {
            // CSWGuiManager::Update's argument, the frame's seconds (_DAT_009f62b0), reaches every control's Draw: the list
            // box's held arrow repeats by it (0.5 s, then every 0.1 s). It was 1.0 here: five rows a frame.
            w.tcall(F_PANEL_DRAW, p, &[dt.to_bits()])?;
            w.reset_scratch();
            draws.extend(w.take_draws());
            // The feats and powers charts' cells (CSWGuiSkillFlow::Draw, gui_chargen.rs `overlay_for`): the list's items,
            // drawn with their panel, so a box in front of it covers them and leaves the rest in view; the new game's,
            // and a level up's over the menu.
            if let Kind::Chargen(c) = &self.kind {
                draws.extend(c.overlay_for(w, p));
            }
            if let Kind::Menu(m) = &self.kind
                && let Some(l) = &m.menu.levelup
            {
                draws.extend(l.overlay_for(w, p));
            }
        }
        draws.extend(w.take_draws());
        if let Kind::Menu(m) = &self.kind {
            draws.extend(m.menu.overlay_draws(w));
        }
        if let Kind::Trade(t) = &self.kind {
            draws.extend(t.trade.overlay_draws(w));
        }
        // The pazaak card being dragged is drawn at the mouse after the panels (CSWGuiPazaakCard::DrawDragDrop).
        if let Kind::Pazaak(p) = &mut self.kind {
            draws.extend(p.ui.drag_overlay(w));
        }
        if let Some(name) = &self.backdrop {
            let (width, height) = (self.width as i32, self.height as i32);
            draws.insert(0, Draw::Image { name: name.as_bytes().to_vec(), x: 0, y: 0, w: width, h: height, flip: 0, angle: 0.0, color: [1.0; 3], alpha: 1.0 });
        }
        Ok(draws)
    }

    /// The mouse moved (GUI pixels): the game's HandleMouseMove.
    fn mouse_move(&mut self, x: i32, y: i32) -> Res<()> {
        let m = self.world.manager;
        self.world.tcall(F_MOUSE_MOVE, m, &[x as u32, y as u32])?;
        self.world.reset_scratch();
        if let Kind::Dialog(d) = &mut self.kind {
            d.mouse_moved(&mut self.world)?;
        }
        if let Kind::Chargen(c) = &mut self.kind {
            let hover = self.world.r32(m + manager::HOVER).ok().filter(|&h| h != 0);
            c.hovered(&mut self.world, hover)?;
        }
        if let Kind::Menu(m) = &mut self.kind {
            m.mouse_moved(&mut self.world)?;
        }
        if let Kind::Trade(t) = &mut self.kind {
            t.mouse_moved(&mut self.world)?;
        }
        if let Kind::Pazaak(p) = &mut self.kind {
            p.mouse_moved(&mut self.world)?;
        }
        if let Kind::Options(o) = &mut self.kind {
            o.mouse_moved(&mut self.world)?;
        }
        if let Kind::SaveLoad(s) = &mut self.kind
            && let Some(h) = self.world.r32(m + manager::HOVER).ok().filter(|&h| h != 0)
        {
            s.hover(&mut self.world, h)?;
            for line in s.log.drain(..) {
                println!("{line}");
            }
        }
        Ok(())
    }

    /// The controls of the screen up, by tag.
    fn controls_now(&self) -> Controls {
        match &self.kind {
            Kind::Menu(menu) => menu.menu.controls(),
            Kind::Trade(t) => t.trade.controls(),
            Kind::Pazaak(p) => p.ui.controls(),
            Kind::SaveLoad(s) => s.controls(),
            Kind::Options(o) => o.controls(),
            // The new game's and the level up's screens as they are now (a box a press raised included).
            Kind::Chargen(c) => c.controls(),
            _ => match &self.front {
                Some(f) => f.controls(),
                None => self.controls.clone(),
            },
        }
    }

    /// The control under the mouse, and its tag.
    fn hover(&mut self) -> Option<(u32, String)> {
        let m = self.world.manager;
        let c = self.world.r32(m + manager::HOVER).ok().filter(|&c| c != 0)?;
        let controls = self.controls_now();
        let tag = controls.iter().find(|t| t.2 == c).map(|t| t.0.clone()).unwrap_or_else(|| "?".into());
        Some((c, tag))
    }

    /// The left button on the control under the mouse (its HandleLMouseDown/Up, dispatch table
    /// and ); in a conversation, a release over the replies picks the selected one.
    fn click(&mut self, down: bool) -> Option<String> {
        self.click_with(down, false)
    }

    fn click_with(&mut self, down: bool, double: bool) -> Option<String> {
        let direct = !Self::manager_mouse(&self.kind);
        let m = self.world.manager;
        if direct && down {
            if let Err(e) = self.world.wbits(m + manager::FLAGS, 1, u32::from(double)) {
                eprintln!("click: {e}");
            }
            if double {
                println!("the left button down as a double click");
            }
        }
        let tag = self.click_on(down, double);
        if direct
            && !down
            && let Err(e) = self.world.wbits(m + manager::FLAGS, 1, 0)
        {
            eprintln!("click: {e}");
        }
        tag
    }

    fn manager_mouse(kind: &Kind) -> bool {
        matches!(kind, Kind::Plain | Kind::Options(_) | Kind::SaveLoad(_) | Kind::Chargen(_))
    }

    /// `click_with`'s work: the button to the screen up.
    fn click_on(&mut self, down: bool, double: bool) -> Option<String> {
        if let Kind::Pazaak(p) = &mut self.kind {
            return match p.click(&mut self.world, down) {
                Ok(tag) => tag,
                Err(e) => {
                    eprintln!("click: {e}");
                    None
                }
            };
        }
        if let Kind::Trade(t) = &mut self.kind {
            return match t.click(&mut self.world, down) {
                Ok(tag) => tag,
                Err(e) => {
                    eprintln!("click: {e}");
                    None
                }
            };
        }
        if let Kind::Menu(m) = &mut self.kind {
            return match m.click(&mut self.world, down) {
                Ok(tag) => tag,
                Err(e) => {
                    eprintln!("click: {e}");
                    None
                }
            };
        }
        let (c, tag) = if Self::manager_mouse(&self.kind) {
            // The manager's own buttons (gui_mouse.rs): the release goes to the control that holds the capture, and
            // what the screen does is for the control the framework clicked, none for a scroll bar's part.
            match self.manager_left(down, double) {
                Ok(Some(hit)) => hit,
                Ok(None) => return None,
                Err(e) => {
                    eprintln!("click: {e}");
                    return None;
                }
            }
        } else {
            let (c, tag) = self.hover()?;
            let slot = if down { V_LMOUSE_DOWN } else { V_LMOUSE_UP };
            if let Err(e) = self.world.vcall(c, slot, &[]) {
                eprintln!("{tag}: {e}");
            }
            self.world.reset_scratch();
            (c, tag)
        };
        // A box the main menu raised is modal: its buttons only (gui_main_box.rs).
        if !down && self.main_box.is_some() {
            self.main_box_click(&tag);
            return Some(tag);
        }
        // The main menu's gated buttons (gui_mainmenu.rs `Gate`): nothing until its sixth Draw, nothing once it is
        // being taken down.
        if !down && matches!(self.kind, Kind::Plain) && self.front.is_none() && self.movies.is_none() && self.main_menu.is_some() {
            match self.main_menu_click(&tag) {
                Ok(true) => return Some(tag),
                Ok(false) => {}
                Err(e) => {
                    eprintln!("{tag}: {e}");
                    return Some(tag);
                }
            }
        }
        // The main menu's Load Game opens the save and load screen over it; on that screen a
        // release is the screen's click.
        if !down && matches!(self.kind, Kind::Plain) && tag == "BTN_LOADGAME" {
            if let Err(e) = self.open_load_game() {
                eprintln!("Load Game: {e}");
            }
            return Some(tag);
        }
        if !down && self.front.is_some() {
            if let Some(f) = self.front.as_mut()
                && let Err(e) = f.clicked(&mut self.world, c)
            {
                eprintln!("{tag}: {e}");
            }
            self.front_log();
            return Some(tag);
        }
        if !down && self.movies.is_some() {
            // The mouse over an entry is over the list: its release selects the entry under it.
            let under = match self.movies.as_ref() {
                Some(m) if m.list == c => gui_menu::selected(&mut self.world, c).ok().flatten().map(|(_, row)| row).unwrap_or(c),
                _ => c,
            };
            let outcome = self.movies.as_ref().and_then(|m| m.clicked(under));
            self.movies_outcome(outcome);
            return Some(tag);
        }
        if !down && tag == "BTN_OK" && let Kind::Summary(s) = &mut self.kind {
            // The button's accept event reaches virtual method (0x27, a press).
            let effects = s.input(0x27, true, &crate::gui_summary::Ctx::default());
            println!("statussummary: {effects:?}");
            self.done = !s.open;
            return Some(tag);
        }
        if !down && let Kind::Death(d) = &mut self.kind {
            let choice = match tag.as_str() {
                "BTN_LASTSAVE" => Some(crate::gui_death::Choice::LastSave),
                "BTN_LOADGAME" => Some(crate::gui_death::Choice::LoadGame),
                "BTN_QUIT" => Some(crate::gui_death::Choice::Quit),
                _ => None,
            };
            if let Some(choice) = choice {
                // Whether the install has saves is the caller's to say; the screen alone has none.
                let effects = d.choose(choice, 0, false);
                println!("gameover: {tag}: {effects:?}");
                self.done = effects.iter().any(|e| matches!(e, crate::gui_death::Effect::DeathRemoved(_)));
            }
            return Some(tag);
        }
        if !down && matches!(self.kind, Kind::Plain) && self.front.is_none() && tag == "BTN_MUSIC" {
            if let Err(e) = self.open_music() {
                eprintln!("Music: {e}");
            }
            return Some(tag);
        }
        if !down && matches!(self.kind, Kind::Plain) && tag == "BTN_OPTIONS" {
            if let Err(e) = self.open_options() {
                eprintln!("Options: {e}");
            }
            return Some(tag);
        }
        if !down && let Kind::Options(o) = &mut self.kind {
            if let Err(e) = o.clicked(&mut self.world, c).and_then(|_| self.options_done()) {
                eprintln!("{tag}: {e}");
            }
            return Some(tag);
        }
        if !down && matches!(self.kind, Kind::SaveLoad(_)) {
            if let Err(e) = self.saveload_click(c) {
                eprintln!("{tag}: {e}");
            }
            return Some(tag);
        }
        if !down && let Kind::Dialog(d) = &mut self.kind {
            match d.clicked(&mut self.world, c) {
                Ok(Some(i)) => {
                    if let Err(e) = self.pick(i) {
                        eprintln!("pick: {e}");
                    }
                }
                Ok(None) => {}
                Err(e) => eprintln!("click: {e}"),
            }
        }
        // The new game's press handlers (the feats chart's 0x1f9 and 0x1f8: gui_chargen.rs `pressed`), for the control
        // the manager gave the press (HandleLMouseDown).
        if down && let Kind::Chargen(ch) = &mut self.kind {
            if let Err(e) = ch.pressed(&mut self.world, c) {
                eprintln!("press: {e}");
            }
            self.controls = ch.controls();
        }
        // The release's handler, for the control the framework clicked (event 0x27): a box's OK or Cancel too, which
        // is on the modal panel the manager gives the mouse to.
        if !down && let Kind::Chargen(ch) = &mut self.kind {
            println!("newgame: the release clicked {tag} ({c:#x}) on the {:?} screen (the front screen {:?})", ch.screens.iter().rev().find(|s| s.controls.iter().any(|t| t.2 == c)).map(|s| s.kind), ch.front());
            if let Err(e) = ch.clicked(&mut self.world, c) {
                eprintln!("click: {e}");
            }
            self.controls = ch.controls();
            self.done = ch.bic.is_some() || ch.quit;
            self.chargen_played();
        }
        if !down {
            self.new_game_back();
        }
        Some(tag)
    }

    /// What the Movies menu did (gui_titlemovies.rs): an entry starts its movie (the menu
    /// stays up; the window's caller plays it), Back closes the screen.
    fn movies_outcome(&mut self, outcome: Option<crate::gui_titlemovies::Outcome>) {
        use crate::gui_titlemovies::Outcome;
        match outcome {
            Some(Outcome::Play(name)) => {
                println!("movies menu: plays {name} (skippable {})", crate::gui_titlemovies::PLAYS_SKIPPABLE);
                self.movie = Some(name);
            }
            Some(Outcome::Close) => {
                println!("movies menu: closed (the menu music, the click sound, the modal panel popped)");
                if self.main_menu.is_some() && !self.underneath.is_empty() {
                    // Over the main menu: its panels and controls back, and the menu music (StartMenuMusic).
                    crate::ui_audio::menu_event(MenuEvent::MoviesClosed);
                    let m = self.world.manager;
                    for p in std::mem::take(&mut self.panels) {
                        let _ = self.world.tcall(gui_menu::F_REMOVE_PANEL, m, &[p]);
                    }
                    self.world.reset_scratch();
                    self.panels = std::mem::take(&mut self.underneath);
                    self.controls = std::mem::take(&mut self.main_controls);
                    self.movies = None;
                } else {
                    self.done = true;
                }
            }
            Some(Outcome::Click) => println!("movies menu: click sound"),
            None => {}
        }
    }

    /// Returns the active Redeemed Combat pack manifest path iff Redeemed Combat is toggled ON
    /// and a valid pack exists.
    fn active_redeemed_pack(&self) -> Option<PathBuf> {
        if self.redeemed_combat {
            self.redeemed_pack_candidate.clone()
        } else {
            None
        }
    }

    /// Anchors the animated 16-bit arcade "REDEEMED COMBAT" title logo on the KOTOR II main menu
    /// whenever Redeemed Combat is enabled in Options -> Mods and a pack is available, positioned
    /// cleanly centered beneath `BTN_EXIT` while keeping `LBL_NEWCONTENT` hidden.
    fn apply_redeemed_tagline(&mut self) {
        if self.active_redeemed_pack().is_none() {
            self.redeemed_tagline_rect = None;
            return;
        }
        let panel_off = self
            .panels
            .first()
            .and_then(|&p| gui_menu::extent_of(&mut self.world, p + tsl_gui::obj::panel::EXTENT).ok())
            .map_or((0, 0), |[pl, pt, _, _]| (pl, pt));
        let exit_ext = self
            .controls
            .iter()
            .find(|c| c.0 == "BTN_EXIT")
            .and_then(|c| gui_menu::extent_of(&mut self.world, c.2 + control::EXTENT).ok());
        if let Some([ex_left, ex_top, ex_w, ex_h]) = exit_ext {
            let tag_w = ex_w;
            let tag_left = panel_off.0 + ex_left;
            let tag_top = panel_off.1 + ex_top + ex_h + (ex_h * 26) / 100;
            let tag_h = (ex_h * 95) / 100;
            self.redeemed_tagline_rect = Some([tag_left, tag_top, tag_w, tag_h.max(22)]);
        }
        // Keep the vanilla placeholder label hidden so only our animated 16-bit arcade logo draws.
        if let Some(lbl) = self.controls.iter().find(|c| c.0 == "LBL_NEWCONTENT").map(|c| c.2) {
            let _ = self.world.wbits(lbl + control::FLAGS, control::VISIBLE, 0);
        }
    }

    /// True iff the top-level Main Menu screen is currently visible and showing the Redeemed logo.
    fn should_draw_redeemed_arcade_logo(&self) -> bool {
        self.redeemed_tagline_rect.is_some()
            && self.main_menu.is_some()
            && matches!(self.kind, Kind::Plain)
            && self.front.is_none()
            && self.movies.is_none()
            && self.dev_modules.is_none()
            && self.main_box.is_none()
            && self.underneath.is_empty()
    }

    /// Builds crisp integer-pixel 16-bit arcade quad vertices for the animated vertical
    /// yellow-to-red "REDEEMED COMBAT" main-menu logo (empty when not on the Redeemed main menu).
    fn redeemed_arcade_logo_vertices(&self) -> Vec<Vertex> {
        if !self.should_draw_redeemed_arcade_logo() {
            return Vec::new();
        }
        let Some(rect) = self.redeemed_tagline_rect else {
            return Vec::new();
        };
        build_redeemed_arcade_logo_vertices(rect, self.redeemed_logo_time_s)
    }

    /// The 3D scene behind the main menu (CSWGuiMainMenu's constructor, gui_mainmenu.rs; gui_scene.rs
    /// `main_menu_scene`): the model the last game's CurSithLord names and, for option 4, the last character, drawn
    /// every frame in LBL_3DVIEW (TSL_CHARGEN_VIEWS=0 leaves it out).
    fn main_menu_scene(&mut self, game: &Path) {
        let Some(&panel) = self.panels.first() else { return };
        let o = crate::client_options::ClientOptions::load(&game.join("swkotor2.ini"));
        // TSL_CUR_SITH_LORD=N shows option N's scene (a check of mainmenu05's last character without editing the ini).
        let option = std::env::var("TSL_CUR_SITH_LORD").ok().and_then(|v| v.parse().ok()).unwrap_or(o.cur_sith_lord);
        let last = gui_scene::LastCharacter { gender: o.pc_gender, appearance: o.appearance_type, body_variation: o.body_variation, texture_variation: o.texture_variation };
        let p = gui_menu::Panel { panel, controls: self.controls.clone() };
        let model = gui_mainmenu::scene_model(option);
        let creature = if option == gui_mainmenu::CREATURE_OPTION {
            format!(", the last character (appearance {}, gender {}, body {}, texture {}) at its cutscenedummy playing evil", last.appearance, last.gender, last.body_variation, last.texture_variation)
        } else {
            String::new()
        };
        println!("mainmenu: the 3D scene {model} (CurSithLord {option}) playing {} from 1 s, camera on {} at {}{creature}", gui_mainmenu::SCENE_ANIMATION, gui_mainmenu::SCENE_CAMERA_HOOK, gui_mainmenu::SCENE_FOV);
        if let Err(e) = gui_scene::show_main_menu(&mut self.world, &p, option, last) {
            eprintln!("mainmenu: the scene: {e}");
        }
    }

    /// What the title menu's screen printed since last time, and its close (the plain panels back,
    /// or the window done when it was the whole screen).
    fn front_log(&mut self) {
        let Some(f) = self.front.as_mut() else { return };
        for line in f.take_log() {
            println!("{line}");
        }
        if let Some(m) = f.take_module_start() {
            self.module_start = Some(m);
            self.done = true;
            if self.main_menu.is_some() {
                crate::ui_audio::menu_event(MenuEvent::ModuleStarted);
            }
        }
        if f.closed() {
            let panels = f.panels();
            // The Music screen over the main menu: its Close starts the menu music again (StartMenuMusic).
            if matches!(f, crate::gui_front::Front::Music(_)) && self.main_menu.is_some() && !self.underneath.is_empty() {
                crate::ui_audio::menu_event(MenuEvent::MusicClosed);
            }
            self.front = None;
            let m = self.world.manager;
            for p in panels.into_iter().rev() {
                let _ = self.world.tcall(gui_menu::F_REMOVE_PANEL, m, &[p]);
            }
            self.world.reset_scratch();
            if self.underneath.is_empty() {
                self.done = true;
            } else {
                self.panels = std::mem::take(&mut self.underneath);
            }
        }
    }

    fn main_menu_click(&mut self, tag: &str) -> Res<bool> {
        // The developer module list (the developer switch): BTN_WARP opens it, a row starts the module.
        if self.dev {
            if tag == "BTN_WARP" && self.dev_modules.is_none() {
                self.open_dev_modules()?;
                return Ok(true);
            }
            if self.dev_modules.is_some() {
                // The mouse over a row is over the list: the release is the selected row's.
                let row = match tag.strip_prefix("ROW").map(str::parse::<usize>) {
                    Some(Ok(i)) => Some(i),
                    _ if tag == "LB_MODULES" => self.dev_modules.as_ref().and_then(|(d, _)| gui_menu::selected(&mut self.world, d.list).ok().flatten()).map(|(i, _)| i),
                    _ => None,
                };
                if let Some(i) = row {
                    self.dev_module_pick(i)?;
                    return Ok(true);
                }
            }
        }
        // New Game: its test first (the menu not being taken down, the gate's flag set), then the class
        // selection goes up and the menu down.
        if tag == "BTN_NEWGAME" {
            let Some(g) = self.main_menu.as_ref() else { return Ok(false) };
            if !g.open() {
                println!("mainmenu: {tag} does nothing yet (the gate: drawn {} frames, ready {}, being taken down {})", g.frames, g.ready, g.removing);
                return Ok(true);
            }
            println!("mainmenu: {tag}: the class selection goes up, the menu down");
            if let Err(e) = self.open_new_game() {
                eprintln!("New Game: {e}");
            } else {
                let res = &self.world.host.res;
                crate::ui_audio::menu_new_game(|app| class_selection_names(app, res));
            }
            return Ok(true);
        }
        // The main menu's Co-op (coop_menu.rs): its screen over the menu.
        if tag == "BTN_COOP" {
            let Some(g) = self.main_menu.as_ref() else { return Ok(false) };
            if !g.open() {
                return Ok(true);
            }
            if let Err(e) = self.open_coop() {
                eprintln!("Co-op: {e}");
            }
            return Ok(true);
        }
        let Some(g) = self.main_menu.as_mut() else { return Ok(false) };
        let effects = match tag {
            "BTN_LOADGAME" => g.load_game(true, true),
            "BTN_MOVIES" => g.movies(true),
            "BTN_EXIT" => g.exit(gui_mainmenu::Mode(1)).into_iter().collect(),
            "BTN_OPTIONS" if !g.open() => Vec::new(),
            "BTN_OPTIONS" | "BTN_MUSIC" => return Ok(false),
            _ => return Ok(false),
        };
        if effects.is_empty() {
            println!("mainmenu: {tag} does nothing yet (the gate: drawn {} frames, ready {}, being taken down {})", g.frames, g.ready, g.removing);
            return Ok(true);
        }
        println!("mainmenu: {tag}: {effects:?}");
        for e in effects {
            match e {
                gui_mainmenu::GateEffect::AddSaveLoad => self.open_load_game()?,
                gui_mainmenu::GateEffect::AddTitleMovies => self.open_movies()?,
                gui_mainmenu::GateEffect::Quit => self.done = true,
                gui_mainmenu::GateEffect::MenuMusicFade => crate::ui_audio::menu_event(MenuEvent::MoviesOpened),
                // The menu's own take-down leaves its panel under the next screen, as the viewer's screens stack.
                _ => {}
            }
        }
        Ok(true)
    }

    /// BTN_WARP's event: with the panel not being taken down and the gate's flag set, the list is
    /// filled, shown, the buttons hidden and the mode 2.
    fn open_dev_modules(&mut self) -> Res<()> {
        let (removing, ready) = self.main_menu.as_ref().map_or((false, false), |g| (g.removing, g.ready));
        let mut mode = gui_mainmenu::Mode(1);
        if !mode.open_list(removing, ready) {
            println!("mainmenu: BTN_WARP does nothing yet (the gate: ready {ready}, being taken down {removing})");
            return Ok(());
        }
        let tag_control = |controls: &Controls, tag: &str| controls.iter().find(|c| c.0 == tag).map(|c| c.2);
        let Some(list) = tag_control(&self.controls, "LB_MODULES") else {
            println!("mainmenu: the layout has no LB_MODULES");
            return Ok(());
        };
        // The controls the engine hides while the list is up: the buttons, logo, and optional tagline.
        let hide: Vec<u32> = ["BTN_EXIT", "BTN_WARP", "BTN_NEWGAME", "BTN_LOADGAME", "BTN_MOVIES", "BTN_MUSIC", "BTN_OPTIONS", "LBL_GAMELOGO", "LBL_NEWCONTENT"].iter().filter_map(|t| tag_control(&self.controls, t)).collect();
        let game = self.game.clone();
        let panel = self.panels.first().copied().unwrap_or(0);
        let d = gui_debug::DevModules::open(&mut self.world, &game, list, &hide, panel)?;
        println!("mainmenu: developer module list: {} modules", d.names.len());
        self.controls.extend(d.controls());
        self.dev_modules = Some((d, mode));
        Ok(())
    }

    /// The list's Back events (0x28, 0x2e in mode 2): the buttons shown again, the list hidden, the mode 1.
    fn close_dev_modules(&mut self) -> Res<()> {
        if let Some((d, mode)) = self.dev_modules.as_mut() {
            let effects = mode.input(gui_menu::EV_BACK, true);
            if effects.contains(&gui_mainmenu::Effect::ShowButtons) {
                d.close(&mut self.world)?;
                println!("mainmenu: developer module list closed");
                self.dev_modules = None;
                self.controls.retain(|c| !c.0.starts_with("ROW"));
            }
        }
        Ok(())
    }

    /// A key while the developer list is up: Escape is Back, Enter picks the selected row.
    fn dev_modules_key(&mut self, key: KeyCode) -> Res<()> {
        match key {
            KeyCode::Escape => self.close_dev_modules(),
            KeyCode::Enter | KeyCode::NumpadEnter => {
                let selected = self.dev_modules.as_ref().and_then(|(d, _)| gui_menu::selected(&mut self.world, d.list).ok().flatten());
                match selected {
                    Some((i, _)) => self.dev_module_pick(i),
                    None => Ok(()),
                }
            }
            _ => Ok(()),
        }
    }

    /// A row of the developer list pressed: steps for the module, each printed, then the module started.
    fn dev_module_pick(&mut self, row: usize) -> Res<()> {
        let Some((d, _)) = self.dev_modules.as_ref() else { return Ok(()) };
        // The press goes through the handler button registered; without it the button does nothing.
        if !d.picked(&mut self.world, row)? {
            println!("mainmenu: row {row} has no registered for the click");
            return Ok(());
        }
        let names = d.names.clone();
        // G_PC_LEVEL read from the global variable table: a new game's table has none, so 0.
        let steps = tsl_render::debug_menus::warp_start(true, &names, row, 0);
        for s in &steps {
            println!("mainmenu: warp step {s:?}");
        }
        if let Some(name) = names.get(row)
            && !steps.is_empty()
        {
            println!("the start: redemption {name} --play --scripts");
            self.module_start = Some(name.clone());
            self.done = true;
            crate::ui_audio::menu_event(MenuEvent::ModuleStarted);
        }
        Ok(())
    }

    /// The main menu's New Game, past its test: the new game's screens (gui_chargen.rs) take the
    /// window from the class selection on, as `--gui newgame` runs them; the main menu's panels wait underneath for
    /// the class selection's Back (`new_game_back`). "Play" ends the window with the character file, as there.
    fn open_new_game(&mut self) -> Result<(), String> {
        let mut c = gui_chargen::Chargen::new(&mut self.world, self.seed)?;
        c.press_tag(&mut self.world, "BTN_NEWGAME")?;
        self.underneath = std::mem::take(&mut self.panels);
        self.main_controls = std::mem::replace(&mut self.controls, c.controls());
        self.kind = Kind::Chargen(Box::new(c));
        Ok(())
    }

    /// The character generation's Play from the main menu's new game: the character file is made, and the
    /// menu music fades and stops for the load screen (StartLoadMusic). Once: a second call finds no source.
    /// When opened from Co-op -> Guest Character, saves `guest.bic` and returns straight to the Co-op menu.
    fn chargen_played(&mut self) {
        if self.coop_guest_create
            && let Kind::Chargen(c) = &self.kind
            && let Some(bic) = c.bic.clone()
        {
            let path = crate::coop::guest_bic_path();
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            match std::fs::write(&path, &bic) {
                Ok(()) => println!("coop: saved guest character to {} ({} bytes)", path.display(), bic.len()),
                Err(e) => eprintln!("coop: could not save guest character {}: {e}", path.display()),
            }
            self.coop_guest_create = false;
            self.done = false;
            let Kind::Chargen(c) = std::mem::replace(&mut self.kind, Kind::Plain) else { return };
            let m = self.world.manager;
            for p in c.panels().into_iter().rev() {
                let _ = self.world.tcall(gui_menu::F_REMOVE_PANEL, m, &[p]);
            }
            self.world.reset_scratch();
            self.panels = std::mem::take(&mut self.underneath);
            self.controls = std::mem::take(&mut self.main_controls);
            if let Err(e) = self.open_coop() {
                eprintln!("Co-op: {e}");
            }
            return;
        }
        if self.main_menu.is_some() && matches!(&self.kind, Kind::Chargen(c) if c.bic.is_some()) {
            crate::ui_audio::menu_event(MenuEvent::NewGamePlay);
        }
    }

    /// The class selection's Back in a new game the main menu opened: the
    /// window's own main menu again (its 3D scene, Load Game, Movies, Options) in place of the new game's plain
    /// copy of it, its gate counting its Draws from nothing as a new CSWGuiMainMenu's does.
    fn new_game_back(&mut self) {
        let back = self.main_menu.is_some() && !self.underneath.is_empty() && matches!(&self.kind, Kind::Chargen(c) if c.front() == Some(gui_chargen::Kind::MainMenu));
        if !back {
            return;
        }
        self.coop_host_new = None;
        self.coop_guest_create = false;
        self.coop_join_chargen = None;
        let Kind::Chargen(c) = std::mem::replace(&mut self.kind, Kind::Plain) else { return };
        let m = self.world.manager;
        for p in c.panels().into_iter().rev() {
            let _ = self.world.tcall(gui_menu::F_REMOVE_PANEL, m, &[p]);
        }
        self.world.reset_scratch();
        self.panels = std::mem::take(&mut self.underneath);
        self.controls = std::mem::take(&mut self.main_controls);
        self.done = false;
        if let Some(g) = self.main_menu.as_mut() {
            *g = gui_mainmenu::Gate { cached: g.cached, ..Default::default() };
        }
        println!("mainmenu: the class selection's Back: the main menu again, its gate counting again");
        crate::ui_audio::menu_event(MenuEvent::ClassSelectionBack);
    }

    /// The main menu's Movies: CSWGuiTitleMovies over the main menu, AddPanel(3, 1).
    fn open_movies(&mut self) -> Res<()> {
        let options = crate::movie_ini::MovieOptions::load(&self.game);
        let game = self.game.clone();
        let (panels, controls, menu) = crate::gui_titlemovies::build(&mut self.world, &game, &options)?;
        let m = self.world.manager;
        for &p in &panels {
            self.world.tcall(gui_menu::F_REMOVE_PANEL, m, &[p])?;
            self.world.tcall(F_ADD_PANEL, m, &[p, 3, 1])?;
        }
        self.world.reset_scratch();
        self.underneath = std::mem::replace(&mut self.panels, panels);
        self.main_controls = std::mem::replace(&mut self.controls, controls);
        self.movies = Some(menu);
        Ok(())
    }

    /// The main menu's Music: CSWGuiTitleMusic over the main menu.
    fn open_music(&mut self) -> Res<()> {
        let ini = crate::gui_titlemusic::ini_text(&self.game);
        if self.main_menu.is_some() && crate::ui_audio::active() {
            crate::ui_audio::menu_event(MenuEvent::MusicOpened);
        } else {
            println!("titlemusic: the menu music fades over {} ms, {} ms waited, then stops", crate::gui_titlemusic::MENU_FADE_MS, crate::gui_titlemusic::MENU_WAIT_MS);
        }
        let m = crate::gui_titlemusic::Screen::build(&mut self.world, &ini)?;
        self.underneath = std::mem::take(&mut self.panels);
        self.front = Some(crate::gui_front::Front::Music(Box::new(m)));
        self.front_log();
        Ok(())
    }

    /// The Movies menu's input event, for the list's selected entry.
    fn movies_event(&mut self, event: u32) -> Res<()> {
        let Some(menu) = self.movies.as_ref() else { return Ok(()) };
        let selected = gui_menu::selected(&mut self.world, menu.list)?.map(|(i, _)| i);
        let outcome = menu.event(event, selected);
        self.movies_outcome(outcome);
        Ok(())
    }

    /// The main menu's Load Game (CSWGuiMainMenu's button): CSWGuiSaveLoad built for loading
    /// from the main menu (the constructor's third argument) and added over the main menu.
    fn open_load_game(&mut self) -> Res<()> {
        let mut s = gui_saveload::SaveLoad::new(&mut self.world, gui_saveload::Mode::Load, &self.saves, true, "")?;
        let m = self.world.manager;
        self.world.tcall(F_ADD_PANEL, m, &[s.panel().panel, CREATE_PANEL_FLAGS, 1])?;
        self.world.reset_scratch();
        s.opened(&mut self.world)?;
        for line in s.log.drain(..) {
            println!("{line}");
        }
        self.underneath = std::mem::take(&mut self.panels);
        self.kind = Kind::SaveLoad(Box::new(s));
        Ok(())
    }

    /// The main menu's Co-op: its screen over the main menu, run by the options' stack.
    fn open_coop(&mut self) -> Res<()> {
        crate::coop_menu::set_game(&self.game);
        let file = self.ini.clone().unwrap_or_else(|| self.game.join("swkotor2.ini"));
        let options = crate::client_options::ClientOptions::load(&file);
        let mut o = gui_optmain::MainOptions::new(options, None);
        o.open_coop(&mut self.world)?;
        for line in o.take_log() {
            println!("{line}");
        }
        self.underneath = std::mem::take(&mut self.panels);
        self.kind = Kind::Options(Box::new(o));
        Ok(())
    }

    /// The main menu's Options: CSWGuiOptionsMain over the main menu.
    fn open_options(&mut self) -> Res<()> {
        let file = self.ini.clone().unwrap_or_else(|| self.game.join("swkotor2.ini"));
        let mut options = crate::client_options::ClientOptions::load(&file);
        options.redeemed_combat = self.redeemed_combat;
        options.redeemed_pack_available = self.redeemed_pack_candidate.is_some();
        options.tslrcm_detected = crate::client_options::detect_tslrcm(&self.game);
        options.auto_update = crate::client_options::load_auto_update_pref(self.ini.as_deref()).unwrap_or(true);
        let mut o = gui_optmain::MainOptions::new(options, self.ini.clone());
        o.open(&mut self.world)?;
        for line in o.take_log() {
            println!("{line}");
        }
        self.underneath = std::mem::take(&mut self.panels);
        self.kind = Kind::Options(Box::new(o));
        Ok(())
    }

    /// After the options screens handled something: their log, live Mod toggle sync, and the main
    /// menu back when the first of them closed.
    fn options_done(&mut self) -> Res<()> {
        let (closed, updated_redeemed) = {
            let Kind::Options(o) = &mut self.kind else { return Ok(()) };
            for line in o.take_log() {
                println!("{line}");
            }
            // The Resolution screen's OK: the window takes the mode, as --play's does.
            if let Some(d) = o.display.take() {
                self.display = Some(tsl_render::overlay::DisplayChange { width: d.width, height: d.height, refresh: d.refresh });
            }
            (!o.is_open(), o.options.redeemed_combat)
        };
        if closed {
            self.panels = std::mem::take(&mut self.underneath);
            self.kind = Kind::Plain;
            // What the Co-op screen decided: host a new game, host a save, build a guest
            // character, or join the host's game.
            match crate::coop_menu::take_action() {
                Some(crate::coop_menu::Action::HostNew { config, name }) => {
                    println!("mainmenu: co-op: character creation for new co-op host \"{}\" (port {})", config.lobby_name, config.port);
                    self.coop_host_new = Some((config, name));
                    if let Err(e) = self.open_new_game() {
                        eprintln!("Co-op New Game: {e}");
                        self.coop_host_new = None;
                    } else {
                        let res = &self.world.host.res;
                        crate::ui_audio::menu_new_game(|app| class_selection_names(app, res));
                    }
                }
                Some(crate::coop_menu::Action::HostSave { config, name }) => {
                    println!("mainmenu: co-op: pick the save to host \"{}\" (port {})", config.lobby_name, config.port);
                    self.coop_host = Some((config, name));
                    self.open_load_game()?;
                }
                Some(crate::coop_menu::Action::CreateGuestCharacter) => {
                    println!("mainmenu: co-op: character creation for guest character");
                    self.coop_guest_create = true;
                    if let Err(e) = self.open_new_game() {
                        eprintln!("Co-op Guest Character: {e}");
                        self.coop_guest_create = false;
                    } else {
                        let res = &self.world.host.res;
                        crate::ui_audio::menu_new_game(|app| class_selection_names(app, res));
                    }
                }
                Some(crate::coop_menu::Action::Join { address, name, password, save, bic, needs_character }) => {
                    if needs_character {
                        println!("mainmenu: co-op: host has no free companion yet -- opening character creation before joining {address}");
                        self.coop_join_chargen = Some((address, name, password));
                        if let Err(e) = self.open_new_game() {
                            eprintln!("Co-op Guest Character: {e}");
                            self.coop_join_chargen = None;
                        } else {
                            let res = &self.world.host.res;
                            crate::ui_audio::menu_new_game(|app| class_selection_names(app, res));
                        }
                    } else {
                        println!("mainmenu: co-op: joining {address} with {}", save.display());
                        self.coop_join = Some((address, name, password, save, bic));
                        self.done = true;
                    }
                }
                None => {}
            }
        }
        if self.redeemed_combat != updated_redeemed {
            self.redeemed_combat = updated_redeemed;
            if self.main_menu.is_some() {
                self.apply_redeemed_tagline();
            }
        }
        Ok(())
    }

    /// After the save and load screen handled something: its pick, or its closing.
    fn saveload_done(&mut self) -> Res<()> {
        let Kind::SaveLoad(s) = &mut self.kind else { return Ok(()) };
        for line in s.log.drain(..) {
            println!("{line}");
        }
        if !s.closed {
            return Ok(());
        }
        if let Some(gui_saveload::Outcome::Load(slot)) = s.take_outcome() {
            self.loaded = Some(slot.dir);
            self.done = true;
            // from the main menu: the menu music fades and the load screen stops it.
            if self.main_menu.is_some() {
                crate::ui_audio::menu_event(MenuEvent::LoadGamePicked);
            }
        } else {
            // Closed without a save: no co-op hosting waits for the next Load Game.
            self.coop_host = None;
        }
        let panels = s.panels();
        let m = self.world.manager;
        for p in panels.into_iter().rev() {
            self.world.tcall(gui_menu::F_REMOVE_PANEL, m, &[p])?;
        }
        self.world.reset_scratch();
        self.panels = std::mem::take(&mut self.underneath);
        self.kind = Kind::Plain;
        // Load Game took the menu down: when returning to
        // the main menu (not when loading a chosen save slot, which set `self.done = true`), the main
        // loop's DisplayMainMenu makes a new one, whose gate counts its Draws again.
        if !self.done
            && let Some(g) = self.main_menu.as_mut()
            && g.removing
        {
            *g = gui_mainmenu::Gate { cached: g.cached, ..Default::default() };
            println!("mainmenu: DisplayMainMenu: a new main menu, its gate counting again");
            crate::ui_audio::menu_event(MenuEvent::DisplayMainMenu);
        }
        Ok(())
    }

    fn saveload_click(&mut self, c: u32) -> Res<()> {
        if let Kind::SaveLoad(s) = &mut self.kind {
            s.click(&mut self.world, c)?;
        }
        self.saveload_done()
    }

    /// An input event for the save and load screen: its own handler, then the list's.
    fn saveload_event(&mut self, event: u32) -> Res<()> {
        let Kind::SaveLoad(s) = &mut self.kind else { return Ok(()) };
        let act = s.event(&mut self.world, event)?;
        if act == gui_menu::Act::Pass {
            let p = s.panel().panel;
            self.world.tcall(gui_menu::F_PANEL_HANDLE_INPUT, p, &[event, 1])?;
            self.world.reset_scratch();
        }
        self.saveload_done()
    }

    /// The control tagged `tag` clicked: the mouse moved to its middle, the button pressed and released.
    fn click_tag(&mut self, tag: &str) -> Result<(), String> {
        self.press_tag(tag, true)
    }

    /// The mouse on the control with this tag, and (`press`) a click on it.
    fn press_tag(&mut self, tag: &str, press: bool) -> Result<(), String> {
        let stop = |e: tsl_gui::world::Stop| e.to_string();
        let controls = self.controls_now();
        let c = controls.iter().rev().find(|t| t.0.eq_ignore_ascii_case(tag)).map(|t| t.2).ok_or_else(|| format!("no {tag} on the screen up"))?;
        let mut e = self.world.rext(c + control::EXTENT).map_err(stop)?;
        // A list's items are placed inside the list: the save screen's entries.
        let in_list = if tag.to_ascii_uppercase().starts_with("ROW") {
            Some(["LB_GAMES", "LB_RESOLUTIONS", "LST_EventList", "LB_MOVIES", "LB_MUSIC", "LB_MODULES", "LB_OPTIONS"].into_iter().find(|l| controls.iter().any(|t| t.0 == *l)).unwrap_or("LB_GAMES"))
        } else if tag.to_ascii_uppercase().starts_with("ITEM") {
            Some("LB_OPTIONS")
        } else {
            None
        };
        if let Some(list_tag) = in_list
            && let Some(list) = controls.iter().find(|t| t.0 == list_tag).map(|t| t.2)
        {
            let l = self.world.rext(list + control::EXTENT).map_err(stop)?;
            e.left += l.left;
            e.top += l.top;
        }
        // A panel that is not at the origin (the container window, centred, the debug menus', the options'):
        // its controls' extents are relative to it (the panel's extent is at +4).
        let (ox, oy) = self.panel_origin_of(c)?;
        e.left += ox;
        e.top += oy;
        if std::env::var_os("TSL_GUI_DEBUG").is_some() {
            println!("click_tag {tag}: extent {e:?}");
        }
        self.mouse_move(e.left + e.width / 2, e.top + e.height / 2).map_err(stop)?;
        // The mouse over an entry is over the list.
        let expected = match in_list {
            Some(list_tag) => controls.iter().find(|t| t.0 == list_tag).map_or(c, |t| t.2),
            None => c,
        };
        // A pazaak card's face label sits over its button and takes the mouse.
        let face = if matches!(self.kind, Kind::Pazaak(_)) { controls.iter().find(|t| t.0.eq_ignore_ascii_case(&tag.to_ascii_uppercase().replacen("BTN_", "LBL_", 1))).map(|t| t.2) } else { None };
        // (Nothing under the mouse is not the control either: a row scrolled out of its list's view is not clickable.)
        let over = self.hover().map(|h| h.0);
        if over != Some(expected) && over != Some(c) && face.is_none_or(|f| over != Some(f)) {
            return Err(format!("{tag} isn't under the mouse at {},{} (something is over it)", e.left + e.width / 2, e.top + e.height / 2));
        }
        if press {
            self.click(true);
            self.click(false);
        }
        Ok(())
    }

    /// The new game's screens, if this is it.
    /// The movie an entry of the Movies menu started, taken.
    pub(crate) fn take_movie(&mut self) -> Option<String> {
        self.movie.take()
    }

    pub(crate) fn chargen(&mut self) -> Option<&mut gui_chargen::Chargen> {
        match &mut self.kind {
            Kind::Chargen(c) => Some(c),
            _ => None,
        }
    }

    /// Text typed (the name screen's edit box).
    fn typed(&mut self, text: &str) -> Res<()> {
        if let Kind::Chargen(c) = &mut self.kind {
            c.typed(&mut self.world, text)?;
        }
        if let Kind::Menu(m) = &mut self.kind {
            m.typed(&mut self.world, text)?;
        }
        Ok(())
    }

    /// One `--steps` step for the new game's screens: `click=TAG`, `hover=TAG`, `type=TEXT`,
    /// `key=NAME`, `mouse=X,Y`, `wait=SECONDS` (frames at 30 a second) or `shot=FILE.png`; on the feats
    /// chart `click=FEAT:ROW,COLUMN`, `doubleclick=FEAT:ROW,COLUMN` and `hover=FEAT:ROW,COLUMN`; the mouse's
    /// other steps are gui_mouse.rs's `mouse_step`.
    fn step(&mut self, step: &str) -> Result<(), String> {
        let (what, value) = step.split_once('=').ok_or_else(|| format!("--steps: {step} isn't WHAT=VALUE"))?;
        let stop = |e: tsl_gui::world::Stop| e.to_string();
        match what {
            "click" if matches!(self.kind, Kind::Menu(_) | Kind::Trade(_) | Kind::Pazaak(_) | Kind::SaveLoad(_) | Kind::Plain | Kind::Options(_)) => self.click_tag(value)?,
            "hover" if matches!(self.kind, Kind::Menu(_) | Kind::Options(_) | Kind::Pazaak(_)) => self.press_tag(value, false)?,
            // `drag=FROM>TO`: the button pressed on FROM, the mouse taken to TO in a frame and let go there (a pazaak card).
            "drag" if matches!(self.kind, Kind::Pazaak(_)) => {
                let (from, to) = value.split_once('>').ok_or("drag=FROM>TO")?;
                self.press_tag(from, false)?;
                self.click(true);
                self.press_tag(to, false)?;
                self.frame(1.0 / 30.0).map_err(stop)?;
                self.click(false);
            }
            // `dragto=FROM>TO`: the same without the release, the card held over TO (for a screenshot of the drag).
            "dragto" if matches!(self.kind, Kind::Pazaak(_)) => {
                let (from, to) = value.split_once('>').ok_or("dragto=FROM>TO")?;
                self.press_tag(from, false)?;
                self.click(true);
                self.press_tag(to, false)?;
                self.frame(1.0 / 30.0).map_err(stop)?;
            }
            // `click=FEAT:ROW,COLUMN`, `doubleclick=FEAT:ROW,COLUMN`, `hover=FEAT:ROW,COLUMN` (from 1): the mouse to the
            // middle of that cell of the feats chart, then the left button down and up there (twice for a double click,
            // the second press as Windows' WM_LBUTTONDBLCLK) as the window's events do.
            "click" | "doubleclick" | "hover" if value.starts_with("FEAT:") && matches!(self.kind, Kind::Chargen(_)) => {
                let (row, col) = value["FEAT:".len()..].split_once(',').ok_or("FEAT:ROW,COLUMN")?;
                let (row, col): (usize, usize) = (row.trim().parse().map_err(|e| format!("FEAT row: {e}"))?, col.trim().parse().map_err(|e| format!("FEAT column: {e}"))?);
                let Kind::Chargen(c) = &self.kind else { unreachable!() };
                let (x, y) = c.feat_cell_point(&mut self.world, row.saturating_sub(1), col.saturating_sub(1))?;
                println!("{what} {value}: the mouse to ({x}, {y})");
                self.mouse_move(x, y).map_err(stop)?;
                let over = self.hover().map(|h| h.1);
                if !matches!(over.as_deref(), Some("LB_FEATS" | "LB_POWERS")) {
                    return Err(format!("{value}: the mouse at ({x}, {y}) is over {over:?}, not the chart (LB_FEATS, LB_POWERS)"));
                }
                if what != "hover" {
                    self.click(true);
                    self.click(false);
                }
                if what == "doubleclick" {
                    self.click_with(true, true);
                    self.click(false);
                }
            }
            "click" | "hover" => {
                let Kind::Chargen(c) = &mut self.kind else { return Err("--steps click/hover need the new game's screens".into()) };
                if what == "click" {
                    c.press_tag(&mut self.world, value)?
                } else {
                    c.hover_tag(&mut self.world, value)?
                }
                self.controls = c.controls();
                self.done = c.bic.is_some() || c.quit || c.levelup.as_ref().is_some_and(|l| l.over);
                self.chargen_played();
                self.new_game_back();
            }
            // The game's input event number to the front screen's handler (a press: `event=0x30`; a release:
            // `release=0x30`), as the manager hands it over (gui_chargen_events.rs).
            "event" | "release" => {
                let Kind::Chargen(c) = &mut self.kind else { return Err("--steps event/release need the new game's screens".into()) };
                let n = match value.strip_prefix("0x") {
                    Some(h) => u32::from_str_radix(h, 16),
                    None => value.parse::<u32>(),
                }
                .map_err(|e| format!("{what}: {e}"))?;
                let pressed = u32::from(what == "event");
                println!("newgame: {what} {n:#x} to the front screen");
                if !c.event(&mut self.world, n, pressed).map_err(stop)? {
                    println!("newgame: the front screen's handler is not one of the standalone ones: no effect");
                }
                self.controls = c.controls();
                self.done = c.bic.is_some() || c.quit || c.levelup.as_ref().is_some_and(|l| l.over);
                self.chargen_played();
                self.new_game_back();
            }
            "type" => self.typed(value).map_err(stop)?,
            "key" => {
                let key = key_named(value).ok_or_else(|| format!("--steps: no key {value}"))?;
                self.key(key).map_err(stop)?;
            }
            "mouse" => {
                let (x, y) = value.split_once(',').ok_or("mouse=X,Y")?;
                let (x, y) = (x.trim().parse().map_err(|e| format!("mouse: {e}"))?, y.trim().parse().map_err(|e| format!("mouse: {e}"))?);
                self.mouse_move(x, y).map_err(stop)?;
            }
            "shot" => screenshot(self, Path::new(value))?,
            "wait" => {
                let secs: f32 = value.parse().map_err(|e| format!("wait: {e}"))?;
                for _ in 0..(secs * 30.0).round() as u32 {
                    self.frame(1.0 / 30.0).map_err(stop)?;
                }
            }
            other => {
                if !self.mouse_step(other, value)? {
                    return Err(format!("--steps: unknown step {other}"));
                }
            }
        }
        Ok(())
    }

    /// An input event (a key, the wheel) for the screen: the conversation's handler.
    fn input(&mut self, event: u32) -> Res<()> {
        if let Kind::Menu(m) = &mut self.kind {
            return m.input(&mut self.world, event);
        }
        if let Kind::Trade(t) = &mut self.kind {
            return t.input(&mut self.world, event);
        }
        if let Kind::Pazaak(p) = &mut self.kind {
            return p.input(&mut self.world, event);
        }
        let Kind::Dialog(d) = &mut self.kind else { return Ok(()) };
        if let Some(i) = d.input(&mut self.world, event)? {
            self.pick(i)?;
        }
        Ok(())
    }

    /// A key pressed: 1-9, the arrows, Enter or Space as the game's input events.
    fn key(&mut self, key: KeyCode) -> Res<()> {
        if self.main_box.is_some() && self.main_box_key(key) {
            return Ok(());
        }
        if let Kind::Chargen(c) = &mut self.kind {
            c.key(&mut self.world, key)?;
            self.controls = c.controls();
            self.done = c.bic.is_some() || c.quit;
            self.chargen_played();
            return Ok(());
        }
        if matches!(self.kind, Kind::Menu(_) | Kind::Trade(_) | Kind::Pazaak(_)) {
            return match gui_menu::menu_event(key) {
                Some(e) => self.input(e),
                None => Ok(()),
            };
        }
        if let Kind::Summary(s) = &mut self.kind {
            let event = match key {
                KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => Some(0x27),
                KeyCode::Escape => Some(0x28),
                _ => None,
            };
            if let Some(e) = event {
                let effects = s.input(e, true, &crate::gui_summary::Ctx::default());
                println!("statussummary: {effects:?}");
                self.done = !s.open;
            }
            return Ok(());
        }
        if let Kind::Death(d) = &mut self.kind {
            // virtual method's events: Enter the last save, Escape the quit.
            let event = match key {
                KeyCode::Enter | KeyCode::NumpadEnter => Some(crate::gui_death::EV_ACCEPT),
                KeyCode::Escape => Some(crate::gui_death::EV_QUIT),
                _ => None,
            };
            if let Some(choice) = event.and_then(|e| crate::gui_death::choice_of(e, true, true)) {
                let effects = d.choose(choice, 0, false);
                println!("gameover: {choice:?}: {effects:?}");
                self.done = effects.iter().any(|e| matches!(e, crate::gui_death::Effect::DeathRemoved(_)));
            }
            return Ok(());
        }
        if matches!(self.kind, Kind::SaveLoad(_)) {
            return match gui_menu::menu_event(key) {
                Some(e) => self.saveload_event(e),
                None => Ok(()),
            };
        }
        if let Kind::Options(o) = &mut self.kind {
            // A text field of the screen (the Co-op screen's address and name) takes it first.
            if o.text_key(&mut self.world, key)? {
                return self.options_done();
            }
            // A screen waiting for a key (key mapping) takes it first.
            if let Some(name) = crate::gui_keymap::key_name(key)
                && o.key(&mut self.world, name)?
            {
                return self.options_done();
            }
            if let Some(e) = gui_menu::menu_event(key) {
                o.input(&mut self.world, e)?;
            }
            return self.options_done();
        }
        if self.dev_modules.is_some() && self.front.is_none() {
            return self.dev_modules_key(key);
        }
        if self.front.is_some() {
            let arrows = self.front.as_ref().is_some_and(crate::gui_front::Front::takes_arrows);
            let event = match key {
                KeyCode::Escape => Some(gui_menu::EV_BACK),
                KeyCode::Enter | KeyCode::NumpadEnter => Some(gui_menu::EV_ACCEPT),
                KeyCode::ArrowLeft => Some(0x2f),
                KeyCode::ArrowRight => Some(0x30),
                KeyCode::ArrowUp if arrows => Some(0x31),
                KeyCode::ArrowDown if arrows => Some(0x32),
                _ => None,
            };
            if let (Some(e), Some(f)) = (event, self.front.as_mut()) {
                f.event(&mut self.world, e)?;
            }
            self.front_log();
            return Ok(());
        }
        if self.movies.is_some() {
            let event = match key {
                KeyCode::Escape => Some(gui_menu::EV_BACK),
                KeyCode::Enter | KeyCode::NumpadEnter => Some(gui_menu::EV_ACCEPT),
                _ => None,
            };
            return match event {
                Some(e) => self.movies_event(e),
                None => Ok(()),
            };
        }
        match event_of(key) {
            Some(e) => self.input(e),
            None => Ok(()),
        }
    }
}

/// The game's input event for a key (CSWGuiDialog::HandleInputEvent's).
pub(crate) fn event_of(key: KeyCode) -> Option<u32> {
    use KeyCode::*;
    let digit = [Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9];
    let pad = [Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9];
    if let Some(n) = digit.iter().position(|&k| k == key).or_else(|| pad.iter().position(|&k| k == key)) {
        return Some(gui_dialog::EV_REPLY_1 + n as u32);
    }
    match key {
        ArrowUp => Some(gui_dialog::EV_UP),
        ArrowDown => Some(gui_dialog::EV_DOWN),
        Enter | NumpadEnter | Space => Some(gui_dialog::EV_ACCEPT),
        _ => None,
    }
}

/// `--key` names: 1-9, up, down, enter.
pub(crate) fn key_named(name: &str) -> Option<KeyCode> {
    use KeyCode::*;
    Some(match name.to_ascii_lowercase().as_str() {
        "1" => Digit1,
        "2" => Digit2,
        "3" => Digit3,
        "4" => Digit4,
        "5" => Digit5,
        "6" => Digit6,
        "7" => Digit7,
        "8" => Digit8,
        "9" => Digit9,
        "up" => ArrowUp,
        "down" => ArrowDown,
        "enter" => Enter,
        // The in-game menu's (gui_menu::menu_event).
        "left" => ArrowLeft,
        "right" => ArrowRight,
        "esc" | "escape" => Escape,
        "tab" => Tab,
        // The new game's name screen.
        "backspace" => Backspace,
        k if k.len() == 1 && "uipkljmoqe".contains(k) => match k {
            "u" => KeyU,
            "i" => KeyI,
            "p" => KeyP,
            "k" => KeyK,
            "l" => KeyL,
            "j" => KeyJ,
            "m" => KeyM,
            "o" => KeyO,
            "q" => KeyQ,
            _ => KeyE,
        },
        _ => return None,
    })
}

/// A DLG walked from its first starting entry, each pick following the reply's first link:
/// the texts as the talk table (or the DLG itself) has them. Conditions and scripts aren't
/// run: that is the dialogue code's (tsl-dialogue).
pub struct DlgWalk {
    /// (speaker, text, replies (indices into `replies`)).
    entries: Vec<(String, String, Vec<usize>)>,
    /// (text, entries it leads to).
    replies: Vec<(String, Vec<usize>)>,
    /// The starting entries, in order.
    starts: Vec<usize>,
    at: Option<usize>,
}

impl DlgWalk {
    pub fn load(host: &mut ResHost, name: &str) -> Result<DlgWalk, String> {
        let data = host.res.read(name, "dlg").map_err(|e| e.to_string())?.ok_or_else(|| format!("no {name}.dlg"))?;
        let gff = Gff::parse(&data).map_err(|e| e.to_string())?;
        let text = |s: &tsl_formats::gff::Struct| -> String {
            match s.get("Text") {
                Some(Value::LocString(l)) => match l.strref {
                    Some(r) if r != u32::MAX => host.talk_text(r),
                    _ => l.strings.first().map(|t| t.1.clone()).unwrap_or_default(),
                },
                _ => String::new(),
            }
        };
        let links = |s: &tsl_formats::gff::Struct, list: &str| -> Vec<usize> {
            match s.get(list) {
                Some(Value::List(l)) => l.iter().filter_map(|x| x.get("Index").and_then(Value::as_int)).map(|i| i as usize).collect(),
                _ => Vec::new(),
            }
        };
        let list = |label: &str| match gff.root.get(label) {
            Some(Value::List(l)) => l.clone(),
            _ => Vec::new(),
        };
        let entries = list("EntryList")
            .iter()
            .map(|e| {
                let speaker = match e.get("Speaker") {
                    Some(Value::String(s)) => s.clone(),
                    _ => String::new(),
                };
                (speaker, text(e), links(e, "RepliesList"))
            })
            .collect();
        let replies = list("ReplyList").iter().map(|r| (text(r), links(r, "EntriesList"))).collect();
        let starts = list("StartingList").iter().filter_map(|s| s.get("Index").and_then(Value::as_int)).map(|i| i as usize).collect();
        Ok(DlgWalk { entries, replies, starts, at: None })
    }

    fn node(&mut self, entry: usize) -> Option<Node> {
        let (speaker, text, replies) = self.entries.get(entry)?.clone();
        self.at = Some(entry);
        Some(Node { speaker, entry: text, replies: replies.iter().map(|&r| self.replies.get(r).map(|x| x.0.clone()).unwrap_or_default()).collect(), voice: String::new() })
    }

    /// The first starting entry with a line and a reply with text (the starting list's
    /// conditions aren't run: many conversations begin with a silent entry they pass over).
    pub fn first(&mut self) -> Option<Node> {
        let spoken = |w: &DlgWalk, e: usize| w.entries.get(e).is_some_and(|x| !x.1.is_empty() && x.2.iter().any(|&r| w.replies.get(r).is_some_and(|y| !y.0.is_empty())));
        let f = self.starts.iter().copied().find(|&e| spoken(self, e)).or_else(|| self.starts.first().copied())?;
        self.node(f)
    }

    /// Reply `i` of the entry up: its first entry, or the end.
    pub fn pick(&mut self, i: usize) -> Option<Node> {
        let entry = self.at?;
        let reply = *self.entries.get(entry)?.2.get(i)?;
        let next = *self.replies.get(reply)?.1.first()?;
        self.node(next)
    }
}

// --- Drawing -----------------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    pos: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

const SHADER: &str = r"
struct Screen { size: vec4<f32> };
@group(0) @binding(0) var<uniform> screen: Screen;
@group(0) @binding(1) var samp: sampler;
@group(1) @binding(0) var tex: texture_2d<f32>;
struct Out { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) color: vec4<f32> };
@vertex fn vs(@location(0) pos: vec2<f32>, @location(1) uv: vec2<f32>, @location(2) color: vec4<f32>) -> Out {
    var o: Out;
    o.pos = vec4<f32>(pos.x / screen.size.x * 2.0 - 1.0, 1.0 - pos.y / screen.size.y * 2.0, 0.0, 1.0);
    o.uv = uv;
    o.color = color;
    return o;
}
@fragment fn fs(i: Out) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, i.uv) * i.color;
    return vec4<f32>(pow(max(c.rgb, vec3<f32>(0.0)), vec3<f32>(screen.size.z)), c.a);
}
@fragment fn fs_add(i: Out) -> @location(0) vec4<f32> {
    let t = textureSample(tex, samp, i.uv);
    let rgb = pow(max(t.rgb * i.color.rgb, vec3<f32>(0.0)), vec3<f32>(screen.size.z));
    return vec4<f32>(rgb * (t.a * i.color.a), 1.0);
}
";

/// A run of quads with one texture and one clip rectangle.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Batch {
    texture: String,
    clip: Option<[i32; 4]>,
    first: u32,
    count: u32,
}

/// Cached exact tessellation output for a self-contained widget chunk (either at depth 0 or
/// directly inside an open panel viewport). Stored in a fixed-size 256-slot direct-mapped table
/// so rotating widgets (minimap arrow) never cause unbounded growth or mass-eviction GC spikes.
struct CachedTessChunk {
    key: u64,
    width: u32,
    height: u32,
    parent_vp: Option<Draw>,
    draws: Vec<Draw>,
    vertices: Vec<Vertex>,
    batches: Vec<Batch>,
}

const TESS_CACHE_SETS: usize = 2048;

pub(crate) struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    additive: wgpu::RenderPipeline,
    globals: wgpu::BindGroup,
    screen: wgpu::Buffer,
    texture_layout: wgpu::BindGroupLayout,
    /// Uploaded texture bind group and whether its TXI requests additive blending (e.g. reticles/glows).
    textures: HashMap<String, Option<(wgpu::BindGroup, bool)>>,
    /// The version of each run-time picture uploaded (ResHost's `picture_versions`).
    versions: HashMap<String, u32>,
    white: wgpu::BindGroup,
    /// Persistent GUI quad vertex buffer (grown on demand instead of re-created every frame).
    quad_buffer: Option<(wgpu::Buffer, usize)>,
    /// Fixed-size 2-way set-associative (2048 x 2 = 4096 slots) widget tessellation cache:
    /// holds all ~265 HUD widgets simultaneously with near-zero hash collisions and zero GC spikes.
    tess_cache: Vec<[Option<CachedTessChunk>; 2]>,
    /// Reusable per-frame vertex & batch assembly buffers.
    tess_vertices: Vec<Vertex>,
    tess_batches: Vec<Batch>,
    /// Whole-frame fast-path cache when `(width, height, draws)` is unchanged across frames.
    last_tess_key: (u32, u32, u64),
    last_tess_draws: Vec<Draw>,
    /// Frame counter for `PR_PROFILE_WALK=1` diagnostics.
    draw_frame_count: u64,
}

impl Renderer {
    async fn new(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        format: Option<wgpu::TextureFormat>,
    ) -> Result<(Renderer, wgpu::Adapter, wgpu::TextureFormat, std::sync::Arc<std::sync::atomic::AtomicBool>), String> {
        let adapter = tsl_render::gpu::request_adapter_robust(instance, surface).await?;
        let chosen_format = format.unwrap_or_else(|| {
            surface
                .map(|s| tsl_render::gpu::choose_surface_format(s, &adapter))
                .unwrap_or(TARGET_FORMAT)
        });
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor { label: Some("redemption gui"), required_features: wgpu::Features::empty(), required_limits: wgpu::Limits::default(), memory_hints: wgpu::MemoryHints::Performance, trace: wgpu::Trace::Off })
            .await
            .map_err(|e| format!("no GPU device: {e}"))?;
        let device_lost = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        tsl_render::gpu::install_device_guards(&device, device_lost.clone());
        Ok((Renderer::with_device(device, queue, chosen_format), adapter, chosen_format, device_lost))
    }

    /// The GUI's pipeline on a device another renderer owns (the scene's, for the overlay),
    /// drawing to targets of `format`.
    pub(crate) fn with_device(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat) -> Renderer {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("gui"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gui globals"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gui texture"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("gui"), bind_group_layouts: &[&globals_layout, &texture_layout], push_constant_ranges: &[] });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gui"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let additive = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gui additive"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_add"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
                        alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let screen = device.create_buffer(&wgpu::BufferDescriptor { label: Some("gui screen"), size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let globals = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gui globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: screen.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) }],
        });
        let white = Self::upload(&device, &queue, &texture_layout, 1, 1, &[255; 4]);
        Renderer {
            device,
            queue,
            pipeline,
            additive,
            globals,
            screen,
            texture_layout,
            textures: HashMap::new(),
            versions: HashMap::new(),
            white,
            quad_buffer: None,
            tess_cache: (0..TESS_CACHE_SETS).map(|_| [None, None]).collect(),
            tess_vertices: Vec::new(),
            tess_batches: Vec::new(),
            last_tess_key: (0, 0, 0),
            last_tess_draws: Vec::new(),
            draw_frame_count: 0,
        }
    }

    fn upload(device: &wgpu::Device, queue: &wgpu::Queue, layout: &wgpu::BindGroupLayout, width: u32, height: u32, rgba: &[u8]) -> wgpu::BindGroup {
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gui texture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * width), rows_per_image: Some(height) },
            size,
        );
        let view = texture.create_view(&Default::default());
        device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("gui texture"), layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }] })
    }

    fn texture(&mut self, host: &mut ResHost, name: &str) -> Option<&(wgpu::BindGroup, bool)> {
        // A run-time picture set again since its upload (a live 3D view's frame) is uploaded again.
        if let Some(&v) = host.picture_versions.get(name)
            && self.versions.get(name) != Some(&v)
        {
            self.textures.remove(name);
            self.versions.insert(name.to_string(), v);
        }
        if !self.textures.contains_key(name) {
            let entry = host.texture(name).and_then(|t| {
                let rgba = t.texture.rgba(0, 0).ok()?;
                let additive = t.txi.blending() == tsl_formats::txi::Blending::Additive;
                Some((Self::upload(&self.device, &self.queue, &self.texture_layout, t.texture.width, t.texture.height, &rgba), additive))
            });
            self.textures.insert(name.to_string(), entry);
        }
        self.textures.get(name).and_then(Option::as_ref)
    }

    /// Pre-uploads all textures referenced by `draws` and allocates the initial quad vertex buffer
    /// during startup/load so frame 0 renders without lazy texture decode or buffer creation stalls.
    pub(crate) fn prewarm_textures(&mut self, host: &mut ResHost, draws: &[Draw], gui: (u32, u32)) {
        let (width, height) = (gui.0.max(1), gui.1.max(1));
        self.tessellate_into_scratch(host, draws, (width, height), true);
        let batches = std::mem::take(&mut self.tess_batches);
        for b in &batches {
            if !b.texture.is_empty() {
                self.texture(host, &b.texture);
            }
        }
        let needed = self.tess_vertices.len().max(256);
        self.tess_batches = batches;
        if self.quad_buffer.as_ref().is_none_or(|(_, cap)| *cap < needed) {
            let cap = needed.next_power_of_two();
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gui quads"),
                size: (cap * size_of::<Vertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.quad_buffer = Some((buffer, cap));
        }
    }

    /// Populates `self.tess_vertices` and `self.tess_batches` for `(draws, (width, height))`
    /// using an exact viewport-aware 2-way associative widget cache. All missing chunks in a
    /// frame share a SINGLE lazily created `DrawWorld` so font TXIs, virtual pages, and texture
    /// handles are only initialized once per frame even when ~25 HUD widgets move simultaneously.
    fn tessellate_into_scratch(&mut self, host: &mut ResHost, draws: &[Draw], (width, height): (u32, u32), force_populate: bool) -> (usize, usize, usize) {
        let has_live_pic = !host.picture_versions.is_empty() && draws_have_live_picture(draws);
        let full_hash = if !has_live_pic { hash_draws(width, height, None, draws) } else { 0 };
        if !force_populate
            && !has_live_pic
            && self.last_tess_key == (width, height, full_hash)
            && self.last_tess_draws.as_slice() == draws
        {
            return (1, 1, 0);
        }
        self.tess_vertices.clear();
        self.tess_batches.clear();
        let mut total_chunks = 0usize;
        let mut hits = 0usize;
        let mut misses = 0usize;
        let (parent_vps, chunks) = split_widget_chunks(draws, width, height);
        // Lazily create ONE `DrawWorld` shared across every cache miss in this frame so moving
        // widgets (target reticle, minimap arrow) never pay repeated `DrawWorld::new` / font-TXI costs.
        let mut shared_world: Option<tsl_gui::drawworld::DrawWorld<'_>> = None;
        for (parent_vp_idx, chunk) in chunks {
            total_chunks += 1;
            let parent_vp = parent_vp_idx.map(|idx| &parent_vps[idx]);
            let chunk_live = has_live_pic && draws_have_live_picture(chunk);
            if !chunk_live {
                let key = hash_draws(width, height, parent_vp, chunk);
                let set_idx = (key as usize) & (TESS_CACHE_SETS - 1);
                let set = &mut self.tess_cache[set_idx];
                let hit_way = if set[0].as_ref().is_some_and(|h| {
                    h.key == key && h.width == width && h.height == height && h.parent_vp.as_ref() == parent_vp && h.draws.as_slice() == chunk
                }) {
                    Some(0)
                } else if set[1].as_ref().is_some_and(|h| {
                    h.key == key && h.width == width && h.height == height && h.parent_vp.as_ref() == parent_vp && h.draws.as_slice() == chunk
                }) {
                    Some(1)
                } else {
                    None
                };
                if let Some(way) = hit_way {
                    if way == 1 {
                        set.swap(0, 1);
                    }
                    if let Some(hit) = set[0].as_ref() {
                        append_tess_chunk(&mut self.tess_vertices, &mut self.tess_batches, &hit.vertices, &hit.batches);
                    }
                    hits += 1;
                    continue;
                }
                misses += 1;
                if shared_world.is_none() {
                    shared_world = tsl_gui::drawworld::DrawWorld::new(host, width as i32, height as i32).ok();
                }
                let (verts, batches) = if let Some(w) = shared_world.as_mut() {
                    tessellate_with_world(w, parent_vp, chunk, (width, height))
                } else {
                    (Vec::new(), Vec::new())
                };
                append_tess_chunk(&mut self.tess_vertices, &mut self.tess_batches, &verts, &batches);
                let set = &mut self.tess_cache[set_idx];
                set[1] = set[0].take();
                set[0] = Some(CachedTessChunk {
                    key,
                    width,
                    height,
                    parent_vp: parent_vp.cloned(),
                    draws: chunk.to_vec(),
                    vertices: verts,
                    batches,
                });
            } else {
                misses += 1;
                if shared_world.is_none() {
                    shared_world = tsl_gui::drawworld::DrawWorld::new(host, width as i32, height as i32).ok();
                }
                let (verts, batches) = if let Some(w) = shared_world.as_mut() {
                    tessellate_with_world(w, parent_vp, chunk, (width, height))
                } else {
                    (Vec::new(), Vec::new())
                };
                append_tess_chunk(&mut self.tess_vertices, &mut self.tess_batches, &verts, &batches);
            }
        }
        if !has_live_pic {
            self.last_tess_key = (width, height, full_hash);
            self.last_tess_draws.clear();
            self.last_tess_draws.extend_from_slice(draws);
        } else {
            self.last_tess_key = (0, 0, 0);
            self.last_tess_draws.clear();
        }
        (total_chunks, hits, misses)
    }

    /// Draws the GUI (`gui` pixels, scaled onto a `size` target) over what `target` holds
    /// (or onto black with `clear`), each pixel raised to `gamma` as the game's brightness
    /// pass raises the whole frame, GUI included.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_over(&mut self, host: &mut ResHost, draws: &[Draw], target: &wgpu::TextureView, gui: (u32, u32), size: (u32, u32), clear: bool, gamma: f32) {
        self.draw_over_with_extra(host, draws, &[], target, gui, size, clear, gamma);
    }

    /// Draws the GUI plus optional extra untextured overlay vertices (e.g., the animated 16-bit
    /// arcade "REDEEMED COMBAT" title logo on the main menu) in a single batched pass.
    #[allow(clippy::too_many_arguments)]
    fn draw_over_with_extra(
        &mut self,
        host: &mut ResHost,
        draws: &[Draw],
        extra_verts: &[Vertex],
        target: &wgpu::TextureView,
        gui: (u32, u32),
        size: (u32, u32),
        clear: bool,
        gamma: f32,
    ) {
        let (width, height) = (gui.0.max(1), gui.1.max(1));
        self.draw_frame_count += 1;
        static WALK_PROF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let prof = *WALK_PROF.get_or_init(|| std::env::var("PR_PROFILE_WALK").is_ok_and(|v| !v.is_empty() && v != "0"));
        let t0 = prof.then(std::time::Instant::now);
        let (n_chunks, n_hits, n_misses) = self.tessellate_into_scratch(host, draws, (width, height), false);
        let t1 = prof.then(std::time::Instant::now);
        let mut vertices = std::mem::take(&mut self.tess_vertices);
        let mut batches = std::mem::take(&mut self.tess_batches);
        let base_verts_len = vertices.len();
        let base_batches_len = batches.len();
        if !extra_verts.is_empty() {
            let first = vertices.len() as u32;
            vertices.extend_from_slice(extra_verts);
            batches.push(Batch {
                texture: String::new(),
                clip: None,
                first,
                count: extra_verts.len() as u32,
            });
        }
        self.queue.write_buffer(&self.screen, 0, bytemuck::cast_slice(&[width as f32, height as f32, gamma, 0.0]));
        if self.textures.len() > 512 {
            let needed_tex: std::collections::HashSet<&str> = batches
                .iter()
                .filter(|b| !b.texture.is_empty())
                .map(|b| b.texture.as_str())
                .collect();
            self.textures.retain(|k, _| needed_tex.contains(k.as_str()));
            self.versions.retain(|k, _| needed_tex.contains(k.as_str()));
        }
        for b in &batches {
            if !b.texture.is_empty() {
                self.texture(host, &b.texture);
            }
        }
        let needed = vertices.len().max(1);
        if self.quad_buffer.as_ref().is_none_or(|(_, cap)| *cap < needed) {
            let cap = needed.next_power_of_two();
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gui quads"),
                size: (cap * size_of::<Vertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.quad_buffer = Some((buffer, cap));
        }
        let (buffer, _) = self.quad_buffer.as_ref().expect("gui quad buffer");
        if !vertices.is_empty() {
            self.queue.write_buffer(buffer, 0, bytemuck::cast_slice(&vertices));
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("gui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations { load: if clear { wgpu::LoadOp::Clear(wgpu::Color::BLACK) } else { wgpu::LoadOp::Load }, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            let mut using_additive = false;
            pass.set_bind_group(0, &self.globals, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            // Clip rectangles are GUI pixels; the scissor is the target's.
            let (sx, sy) = (size.0.max(1) as f32 / width as f32, size.1.max(1) as f32 / height as f32);
            for b in &batches {
                let (group, additive) = match self.textures.get(&b.texture) {
                    Some(Some((g, add))) => (g, *add),
                    // A texture the game would find and this install lacks: nothing, as the game.
                    _ if !b.texture.is_empty() => continue,
                    _ => (&self.white, false),
                };
                if additive != using_additive {
                    pass.set_pipeline(if additive { &self.additive } else { &self.pipeline });
                    using_additive = additive;
                }
                let [x, y, w, h] = b.clip.unwrap_or([0, 0, width as i32, height as i32]);
                let (x0, y0) = (x.clamp(0, width as i32), y.clamp(0, height as i32));
                let (x1, y1) = ((x + w).clamp(0, width as i32), (y + h).clamp(0, height as i32));
                if x1 <= x0 || y1 <= y0 {
                    continue;
                }
                let (tx0, ty0) = ((x0 as f32 * sx).floor() as u32, (y0 as f32 * sy).floor() as u32);
                let (tx1, ty1) = (((x1 as f32 * sx).ceil() as u32).min(size.0), ((y1 as f32 * sy).ceil() as u32).min(size.1));
                if tx1 <= tx0 || ty1 <= ty0 {
                    continue;
                }
                pass.set_scissor_rect(tx0, ty0, tx1 - tx0, ty1 - ty0);
                pass.set_bind_group(1, group, &[]);
                pass.draw(b.first..b.first + b.count, 0..1);
            }
        }
        self.queue.submit([encoder.finish()]);
        if let (Some(t0), Some(t1)) = (t0, t1) {
            let f = self.draw_frame_count;
            let tess_ms = (t1 - t0).as_secs_f64() * 1000.0;
            let gpu_ms = t1.elapsed().as_secs_f64() * 1000.0;
            if matches!(f, 5 | 50 | 100 | 200 | 300) {
                eprintln!(
                    "    [gui-draw f={f:03}] tess={tess_ms:.2}ms gpu={gpu_ms:.2}ms | draws={} chunks={n_chunks} hits={n_hits} miss={n_misses} verts={} batches={}",
                    draws.len(),
                    vertices.len(),
                    batches.len(),
                );
            }
        }
        // Restore base cached buffers (without temporary `extra_verts`) so whole-frame cache hits stay exact.
        vertices.truncate(base_verts_len);
        batches.truncate(base_batches_len);
        self.tess_vertices = vertices;
        self.tess_batches = batches;
    }
}

/// Returns `true` if any image draw in `draws` names a runtime live-picture (`:` separator).
fn draws_have_live_picture(draws: &[Draw]) -> bool {
    draws.iter().any(|d| match d {
        Draw::Image { name, .. } | Draw::Buffered { name, .. } => name.contains(&b':'),
        _ => false,
    })
}

/// Splits a frame's draw list into self-contained widget chunks at depth 0, and ALSO splits the
/// direct children inside a visible depth-0 panel `Viewport` (like `mipc28x6`) so static HUD
/// widgets stay cached while dynamic children (rotating minimap arrow) re-tessellate alone.
/// Returns `(parent_vps, chunks)` where each chunk stores only an `Option<usize>` index into
/// `parent_vps` (eliminating hundreds of per-frame `Draw::Viewport` clones).
fn split_widget_chunks(draws: &[Draw], width: u32, height: u32) -> (Vec<Draw>, Vec<(Option<usize>, &[Draw])>) {
    let mut parent_vps: Vec<Draw> = Vec::with_capacity(4);
    let mut out: Vec<(Option<usize>, &[Draw])> = Vec::with_capacity(draws.len().min(300));
    let mut i = 0usize;
    let n = draws.len();
    while i < n {
        if let Draw::Viewport { x, y, w, h, color, alpha } = &draws[i] {
            // Find matching CloseViewport for this depth-0 viewport.
            let mut depth = 1i32;
            let mut j = i + 1;
            while j < n && depth > 0 {
                match &draws[j] {
                    Draw::Viewport { .. } => depth += 1,
                    Draw::CloseViewport => depth -= 1,
                    _ => {}
                }
                if depth == 0 {
                    break;
                }
                j += 1;
            }
            // Only split inside a balanced, non-clipped visible root viewport that has children.
            let valid_root = depth == 0
                && j > i + 1
                && *w > 0
                && *h > 0
                && *x >= 0
                && *y >= 0
                && *x + *w <= width as i32
                && *y + *h <= height as i32;
            if valid_root {
                let has_fill = *color != [-1.0, -1.0, -1.0]
                    && (*color == [-2.0, -2.0, -2.0] || (*alpha * 255.0).round() as i32 > 0);
                if has_fill {
                    let fill_idx = parent_vps.len();
                    parent_vps.push(draws[i].clone());
                    out.push((Some(fill_idx), &[]));
                }
                let is_identity = *x == 0 && *y == 0 && *w == width as i32 && *h == height as i32 && *alpha == 1.0;
                let parent_idx = if is_identity {
                    None
                } else {
                    let idx = parent_vps.len();
                    parent_vps.push(Draw::Viewport {
                        x: *x,
                        y: *y,
                        w: *w,
                        h: *h,
                        color: [-1.0, -1.0, -1.0],
                        alpha: *alpha,
                    });
                    Some(idx)
                };
                // Partition children [i+1 .. j] at child depth == 0 & outside Buffered..Flush.
                let mut start = i + 1;
                let mut child_depth = 0i32;
                let mut in_buf = false;
                for k in (i + 1)..j {
                    match &draws[k] {
                        Draw::Viewport { .. } => child_depth += 1,
                        Draw::CloseViewport => child_depth = (child_depth - 1).max(0),
                        Draw::Buffered { .. } => in_buf = true,
                        Draw::Flush { .. } => in_buf = false,
                        Draw::Image { .. } | Draw::Text { .. } => {}
                    }
                    if child_depth == 0 && !in_buf {
                        out.push((parent_idx, &draws[start..=k]));
                        start = k + 1;
                    }
                }
                if start < j {
                    out.push((parent_idx, &draws[start..j]));
                }
                i = j + 1;
                continue;
            }
            // Unbalanced or clipped viewport: treat whole span as one atomic chunk.
            let end = if depth == 0 { j } else { n - 1 };
            out.push((None, &draws[i..=end]));
            i = end + 1;
            continue;
        }
        // Standalone depth-0 item or Buffered..Flush run.
        let start = i;
        let mut in_buf = matches!(&draws[i], Draw::Buffered { .. });
        while in_buf && i + 1 < n {
            i += 1;
            if matches!(&draws[i], Draw::Flush { .. }) {
                in_buf = false;
            }
        }
        out.push((None, &draws[start..=i]));
        i += 1;
    }
    (parent_vps, out)
}

/// Appends a chunk's vertices and batches into the frame's output buffers, merging adjacent
/// matching `(texture, clip)` batches so GPU draw calls are identical to uncached tessellation.
fn append_tess_chunk(dst_verts: &mut Vec<Vertex>, dst_batches: &mut Vec<Batch>, src_verts: &[Vertex], src_batches: &[Batch]) {
    let base = dst_verts.len() as u32;
    dst_verts.extend_from_slice(src_verts);
    for b in src_batches {
        let first = base + b.first;
        match dst_batches.last_mut() {
            Some(prev) if prev.texture == b.texture && prev.clip == b.clip && prev.first + prev.count == first => {
                prev.count += b.count;
            }
            _ => dst_batches.push(Batch {
                texture: b.texture.clone(),
                clip: b.clip,
                first,
                count: b.count,
            }),
        }
    }
}

/// Deterministic FNV-1a 64-bit hash over `(width, height, parent_vp, draws)` using exact bit representations.
fn hash_draws(width: u32, height: u32, parent_vp: Option<&Draw>, draws: &[Draw]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mix_u32 = |h: &mut u64, v: u32| {
        *h ^= u64::from(v);
        *h = h.wrapping_mul(0x0100_0000_01b3);
    };
    let mix_bytes = |h: &mut u64, bytes: &[u8]| {
        mix_u32(h, bytes.len() as u32);
        for &b in bytes {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    mix_u32(&mut h, width);
    mix_u32(&mut h, height);
    mix_u32(&mut h, parent_vp.is_some() as u32);
    mix_u32(&mut h, draws.len() as u32);
    for d in parent_vp.into_iter().chain(draws.iter()) {
        match d {
            Draw::Image { name, x, y, w, h: dh, flip, angle, color, alpha } => {
                mix_u32(&mut h, 1);
                mix_bytes(&mut h, name);
                mix_u32(&mut h, *x as u32);
                mix_u32(&mut h, *y as u32);
                mix_u32(&mut h, *w as u32);
                mix_u32(&mut h, *dh as u32);
                mix_u32(&mut h, *flip);
                mix_u32(&mut h, angle.to_bits());
                for c in color {
                    mix_u32(&mut h, c.to_bits());
                }
                mix_u32(&mut h, alpha.to_bits());
            }
            Draw::Buffered { name, x, y, w, h: dh, flip, angle, color, alpha } => {
                mix_u32(&mut h, 2);
                mix_bytes(&mut h, name);
                mix_u32(&mut h, *x as u32);
                mix_u32(&mut h, *y as u32);
                mix_u32(&mut h, *w as u32);
                mix_u32(&mut h, *dh as u32);
                mix_u32(&mut h, *flip);
                mix_u32(&mut h, angle.to_bits());
                for c in color {
                    mix_u32(&mut h, c.to_bits());
                }
                mix_u32(&mut h, alpha.to_bits());
            }
            Draw::Viewport { x, y, w, h: dh, color, alpha } => {
                mix_u32(&mut h, 3);
                mix_u32(&mut h, *x as u32);
                mix_u32(&mut h, *y as u32);
                mix_u32(&mut h, *w as u32);
                mix_u32(&mut h, *dh as u32);
                for c in color {
                    mix_u32(&mut h, c.to_bits());
                }
                mix_u32(&mut h, alpha.to_bits());
            }
            Draw::CloseViewport => mix_u32(&mut h, 4),
            Draw::Flush { alpha } => {
                mix_u32(&mut h, 5);
                mix_u32(&mut h, alpha.to_bits());
            }
            Draw::Text { string, alpha } => {
                mix_u32(&mut h, 6);
                mix_bytes(&mut h, &string.text);
                mix_bytes(&mut h, &string.font);
                for c in &string.color {
                    mix_u32(&mut h, c.to_bits());
                }
                mix_u32(&mut h, string.alpha.to_bits());
                mix_u32(&mut h, string.alignment);
                mix_u32(&mut h, string.position.0 as u32);
                mix_u32(&mut h, string.position.1 as u32);
                mix_u32(&mut h, string.size.0 as u32);
                mix_u32(&mut h, string.size.1 as u32);
                mix_u32(&mut h, string.widths.len() as u32);
                for &v in &string.widths {
                    mix_u32(&mut h, v as u32);
                }
                mix_u32(&mut h, string.lengths.len() as u32);
                for &v in &string.lengths {
                    mix_u32(&mut h, v as u32);
                }
                mix_u32(&mut h, string.scale.to_bits());
                mix_u32(&mut h, string.font_scale.to_bits());
                mix_u32(&mut h, string.cursor as u16 as u32);
                for f in &string.fonts {
                    mix_bytes(&mut h, f);
                }
                mix_u32(&mut h, alpha.to_bits());
            }
        }
    }
    h
}

/// The GUI's draws as quads, as the engine draws them: each draw run by the renderer's objects standalone
/// (tsl-gui's draw world: CAurGUIStringInternal::Draw, CAurGUIImageInternal's Draw and
/// DrawBuffered, the flush, AurGUIOpenViewport and AurGUICloseViewport) and their OpenGL turned
/// into quads (gui_gl.rs): the glyphs from the font's cells with the game's texel offsets and
/// placement, the images with their half-texel inset, flips and turns, the viewports nested
/// filled and clipped, the colours and alphas as the engine packs them.
fn tessellate(host: &mut ResHost, draws: &[Draw], (width, height): (u32, u32)) -> (Vec<Vertex>, Vec<Batch>) {
    let gl = crate::gui_gl::frame(host, draws, width, height);
    quads_to_batches(&gl, width, height)
}

/// Tessellates one widget chunk through an existing `DrawWorld` instance so multiple cache misses
/// in a single frame reuse the same loaded font TXIs, virtual pages, and image handles.
fn tessellate_with_world(
    w: &mut tsl_gui::drawworld::DrawWorld<'_>,
    parent_vp: Option<&Draw>,
    chunk: &[Draw],
    (width, height): (u32, u32),
) -> (Vec<Vertex>, Vec<Batch>) {
    if let Some(vp) = parent_vp {
        let _ = w.draw(vp);
    }
    for d in chunk {
        let _ = w.draw(d);
    }
    if parent_vp.is_some() {
        let _ = w.draw(&Draw::CloseViewport);
    }
    let gl = w.take();
    quads_to_batches(&gl, width, height)
}

fn quads_to_batches(gl: &[tsl_gui::gl::Gl], width: u32, height: u32) -> (Vec<Vertex>, Vec<Batch>) {
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut batches: Vec<Batch> = Vec::new();
    for q in crate::gui_gl::quads(gl, width, height) {
        let first = vertices.len() as u32;
        let v: [Vertex; 4] = std::array::from_fn(|i| Vertex { pos: q.corners[i].pos, uv: q.corners[i].uv, color: q.corners[i].colour });
        vertices.extend_from_slice(&[v[0], v[1], v[2], v[0], v[2], v[3]]);
        let clip = Some(q.clip);
        match batches.last_mut() {
            Some(b) if b.texture == q.texture && b.clip == clip && b.first + b.count == first => b.count += 6,
            _ => batches.push(Batch { texture: q.texture, clip, first, count: 6 }),
        }
    }
    (vertices, batches)
}

/// Crisp bold 16-bit arcade pixel bitmap glyphs (`height = 8`, `width = 6` or `7` for `M`)
/// for the animated "REDEEMED COMBAT" main-menu title flair.
fn arcade_glyph_bitmap(ch: char) -> (usize, &'static [&'static str; 8]) {
    const G_R: &[&str; 8] = &[
        "111110",
        "110011",
        "110011",
        "111110",
        "110110",
        "110011",
        "110011",
        "110011",
    ];
    const G_E: &[&str; 8] = &[
        "111111",
        "110000",
        "110000",
        "111110",
        "110000",
        "110000",
        "110000",
        "111111",
    ];
    const G_D: &[&str; 8] = &[
        "111110",
        "110011",
        "110011",
        "110011",
        "110011",
        "110011",
        "110011",
        "111110",
    ];
    const G_M: &[&str; 8] = &[
        "1100011",
        "1110111",
        "1111111",
        "1101011",
        "1100011",
        "1100011",
        "1100011",
        "1100011",
    ];
    const G_C: &[&str; 8] = &[
        "011111",
        "110001",
        "110000",
        "110000",
        "110000",
        "110000",
        "110001",
        "011111",
    ];
    const G_O: &[&str; 8] = &[
        "011110",
        "110011",
        "110011",
        "110011",
        "110011",
        "110011",
        "110011",
        "011110",
    ];
    const G_B: &[&str; 8] = &[
        "111110",
        "110011",
        "110011",
        "111110",
        "110011",
        "110011",
        "110011",
        "111110",
    ];
    const G_A: &[&str; 8] = &[
        "011110",
        "110011",
        "110011",
        "111111",
        "110011",
        "110011",
        "110011",
        "110011",
    ];
    const G_T: &[&str; 8] = &[
        "111111",
        "111111",
        "001100",
        "001100",
        "001100",
        "001100",
        "001100",
        "001100",
    ];
    const G_SP: &[&str; 8] = &[
        "0000",
        "0000",
        "0000",
        "0000",
        "0000",
        "0000",
        "0000",
        "0000",
    ];
    match ch {
        'R' => (6, G_R),
        'E' => (6, G_E),
        'D' => (6, G_D),
        'M' => (7, G_M),
        'C' => (6, G_C),
        'O' => (6, G_O),
        'B' => (6, G_B),
        'A' => (6, G_A),
        'T' => (6, G_T),
        _ => (4, G_SP),
    }
}

/// Builds untextured retro 16-bit pixel-art quads for the animated vertical yellow-to-red
/// "REDEEMED COMBAT" title logo centered inside `rect = [left, top, width, height]`.
fn build_redeemed_arcade_logo_vertices(rect: [i32; 4], time_s: f32) -> Vec<Vertex> {
    const LABEL: &str = "REDEEMED COMBAT";
    const ROWS: usize = 8;
    // 7-stop quantized 16-bit arcade vertical fire palette (electric yellow top -> crimson red bottom).
    const PALETTE_16BIT: [[f32; 3]; 7] = [
        [1.00, 0.97, 0.36], // 0: Electric arcade lemon-yellow
        [1.00, 0.84, 0.14], // 1: Blazing arcade gold-yellow
        [1.00, 0.64, 0.07], // 2: Molten amber-gold
        [0.99, 0.43, 0.05], // 3: Arcade flame orange
        [0.93, 0.22, 0.06], // 4: Hot vermilion red-orange
        [0.80, 0.09, 0.09], // 5: Deep arcade crimson
        [0.56, 0.03, 0.10], // 6: Dark ember red
    ];

    let mut cols: Vec<u8> = Vec::with_capacity(116);
    for (ci, ch) in LABEL.chars().enumerate() {
        let (w, rows) = arcade_glyph_bitmap(ch);
        if ci > 0 {
            cols.push(0);
        }
        for x in 0..w {
            let mut mask = 0u8;
            for (y, row) in rows.iter().enumerate() {
                if row.as_bytes().get(x) == Some(&b'1') {
                    mask |= 1u8 << y;
                }
            }
            cols.push(mask);
        }
    }
    let grid_w = cols.len();
    if grid_w == 0 || rect[2] <= 0 || rect[3] <= 0 {
        return Vec::new();
    }

    // Integer-snapped retro pixel size sized to sit flush with `BTN_EXIT`'s width with crisp breathing room.
    let px = ((rect[2] as f32) / (grid_w as f32 + 18.0)).floor().clamp(2.0, 4.0);
    let logo_w = grid_w as f32 * px;
    let logo_h = ROWS as f32 * px;
    let origin_x = (rect[0] as f32 + (rect[2] as f32 - logo_w) * 0.5).round();
    let origin_y = (rect[1] as f32 + (rect[3] as f32 - logo_h) * 0.5).round();

    // Quantized 14 fps retro arcade animation step for authentic 16-bit palette cycling snap!
    let t = if time_s.is_finite() { time_s.max(0.0) } else { 0.0 };
    let tq = (t * 14.0).floor() / 14.0;
    let sweep_cycle = tq % 2.8;
    let sweep_active = sweep_cycle < 1.1;
    let sweep_pos = -10.0 + (sweep_cycle / 1.1) * (grid_w as f32 + 28.0);

    let mut verts: Vec<Vertex> = Vec::with_capacity(grid_w * ROWS * 12);
    let mut push_px = |x: f32, y: f32, w: f32, h: f32, color: [f32; 4]| {
        let v0 = Vertex { pos: [x, y], uv: [0.0, 0.0], color };
        let v1 = Vertex { pos: [x + w, y], uv: [1.0, 0.0], color };
        let v2 = Vertex { pos: [x + w, y + h], uv: [1.0, 1.0], color };
        let v3 = Vertex { pos: [x, y + h], uv: [0.0, 1.0], color };
        verts.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
    };

    let solid_at = |gx: isize, gy: isize| -> bool {
        if gx < 0 || gy < 0 || gx >= grid_w as isize || gy >= ROWS as isize {
            return false;
        }
        (cols[gx as usize] & (1u8 << (gy as u8))) != 0
    };

    let shadow_col = [0.05, 0.01, 0.02, 0.86];
    let border_col = [0.09, 0.02, 0.03, 0.96];

    // Pass 1: Stepped 16-bit drop shadow (+1 px right, +2 px down).
    for gx in 0..grid_w {
        let mask = cols[gx];
        if mask == 0 {
            continue;
        }
        let x = origin_x + (gx as f32 + 1.0) * px;
        for gy in 0..ROWS {
            if (mask & (1u8 << gy)) != 0 {
                push_px(x, origin_y + (gy as f32 + 2.0) * px, px, px, shadow_col);
            }
        }
    }

    // Pass 2: Crisp 1-pixel dark obsidian arcade outline around every lit glyph pixel.
    for gx in -1..=(grid_w as isize) {
        for gy in -1..=(ROWS as isize) {
            if solid_at(gx, gy) {
                continue;
            }
            if solid_at(gx - 1, gy) || solid_at(gx + 1, gy) || solid_at(gx, gy - 1) || solid_at(gx, gy + 1) {
                push_px(origin_x + gx as f32 * px, origin_y + gy as f32 * px, px, px, border_col);
            }
        }
    }

    // Pass 3: Animated vertical yellow-to-red 16-bit fire gradient + scanline bevel + diagonal glint.
    for gx in 0..grid_w {
        let mask = cols[gx];
        if mask == 0 {
            continue;
        }
        let x = origin_x + gx as f32 * px;
        let wave = 0.16 * (gx as f32 * 0.24 - tq * 4.8).sin() + 0.07 * (gx as f32 * 0.55 + tq * 2.9).cos();
        for gy in 0..ROWS {
            if (mask & (1u8 << gy)) == 0 {
                continue;
            }
            let base_v = gy as f32 / (ROWS as f32 - 1.0);
            let grad_v = (base_v + wave).clamp(0.0, 0.999);
            let band = ((grad_v * PALETTE_16BIT.len() as f32) as usize).min(PALETTE_16BIT.len() - 1);
            let mut rgb = PALETTE_16BIT[band];

            // Crisp 16-bit scanline contrast & top-crest highlight.
            if gy == 0 {
                rgb[0] = (rgb[0] + 0.08).min(1.0);
                rgb[1] = (rgb[1] + 0.08).min(1.0);
                rgb[2] = (rgb[2] + 0.18).min(1.0);
            } else if gy % 2 == 1 {
                rgb[0] *= 0.94;
                rgb[1] *= 0.93;
                rgb[2] *= 0.92;
            }

            // Periodic 16-bit diagonal specular glint sweeping left-to-right across the letters!
            if sweep_active {
                let diag = gx as f32 + gy as f32 * 1.8 - sweep_pos;
                if diag.abs() <= 1.65 {
                    rgb = [1.00, 0.99, 0.84];
                } else if diag.abs() <= 3.1 {
                    rgb[0] = (rgb[0] * 0.45 + 0.55).min(1.0);
                    rgb[1] = (rgb[1] * 0.45 + 0.52).min(1.0);
                    rgb[2] = (rgb[2] * 0.45 + 0.22).min(1.0);
                }
            }

            push_px(x, origin_y + gy as f32 * px, px, px, [rgb[0], rgb[1], rgb[2], 1.0]);
        }
    }

    // Pass 4: Flanking 16-bit retro arcade wing dashes & animated twinkling pixel stars!
    let star_phase_l = ((tq * 6.0) as usize) % 4;
    let star_phase_r = (star_phase_l + 2) % 4;
    let mut draw_star = |cx: f32, cy: f32, phase: usize| {
        let core = match phase {
            0 => [1.00, 0.98, 0.52, 1.0],
            1 => [1.00, 0.80, 0.18, 1.0],
            2 => [0.98, 0.45, 0.08, 1.0],
            _ => [1.00, 0.88, 0.28, 1.0],
        };
        let arm = [0.95, 0.30, 0.06, 0.92];
        push_px(cx - px, cy, px * 3.0, px, border_col);
        push_px(cx, cy - px, px, px * 3.0, border_col);
        push_px(cx, cy, px, px, core);
        if phase == 0 || phase == 1 {
            push_px(cx - px, cy, px, px, arm);
            push_px(cx + px, cy, px, px, arm);
            push_px(cx, cy - px, px, px, arm);
            push_px(cx, cy + px, px, px, arm);
        }
    };

    let mid_y = origin_y + 3.0 * px;
    let lx_star = origin_x - 5.0 * px;
    let rx_star = origin_x + (grid_w as f32 + 4.0) * px;
    draw_star(lx_star, mid_y, star_phase_l);
    draw_star(rx_star, mid_y, star_phase_r);

    // Compact twin-row yellow-to-red arcade wing accents outside the stars.
    let wing_pulse = if ((tq * 7.0) as usize) % 2 == 0 { 0 } else { 1 };
    let wing_top = PALETTE_16BIT[wing_pulse];
    let wing_bot = PALETTE_16BIT[4 + wing_pulse];
    for &(wx, dir) in &[(lx_star - 3.0 * px, -1.0f32), (rx_star + 3.0 * px, 1.0f32)] {
        for step in 0..4 {
            let sx = wx + dir * step as f32 * px;
            push_px(sx, mid_y - px, px, px * 3.0, border_col);
            push_px(sx, mid_y - 0.5 * px, px, px, [wing_top[0], wing_top[1], wing_top[2], 0.95]);
            if step < 3 {
                push_px(sx, mid_y + 0.5 * px, px, px, [wing_bot[0], wing_bot[1], wing_bot[2], 0.95]);
            }
        }
    }

    verts
}

// --- Running ---------------------------------------------------------------------------------

struct Args {
    game: PathBuf,
    screen: Option<String>,
    width: u32,
    height: u32,
    screenshot: Option<PathBuf>,
    mouse: Option<(i32, i32)>,
    keys: Vec<KeyCode>,
    module: Option<String>,
    dlg: Option<String>,
    backdrop: Option<String>,
    save: Option<PathBuf>,
    /// --saves: the saves folder the Load Game and Save Game screens list.
    saves: Option<PathBuf>,
    /// --ini: the swkotor2.ini the options screens read and write (default: the install's, read only).
    ini: Option<PathBuf>,
    /// --steps: the new game's steps run before the screenshot or the window.
    steps: Vec<String>,
    /// --bic-out: where "Play" writes the character file.
    bic_out: Option<PathBuf>,
    /// --seed: the class selection's rand seed.
    seed: u32,
    /// --click: the left button pressed and released where --mouse put it, this many times.
    clicks: u32,
    /// The start-up movies before the main menu (intro.rs).
    intro: crate::intro::Flags,
    /// --sound: the GUI's sounds and a conversation's voice-over.
    sound: bool,
    /// --debug-menus: the developer switch.
    debug_menus: bool,
    /// --texture-pack: the texture pack the game this menu starts is to use.
    texture_pack: Option<String>,
    /// --client (else TSL_CLIENT): the client that draws the game this menu starts (playsim.rs `ClientMode`).
    client: Option<crate::playsim::ClientMode>,
    /// --redeemed-pack FILE: opt-in Redeemed Combat pack manifest path (toggled in Options -> Mods).
    redeemed_pack: Option<PathBuf>,
    /// --no-update: skip background GitHub Release update check for this launch.
    no_update: bool,
}

impl Args {
    /// What the game this menu starts goes on with (newgame.rs `Passed`).
    fn passed(&self, active_redeemed_pack: Option<PathBuf>) -> crate::newgame::Passed {
        crate::newgame::Passed { sound: self.sound, saves: self.saves.clone(), ini: self.ini.clone(), texture_pack: self.texture_pack.clone(), client: self.client, redeemed_pack: active_redeemed_pack }
    }

    fn new(game: PathBuf) -> Args {
        Args { game, screen: None, width: 1280, height: 720, screenshot: None, mouse: None, keys: Vec::new(), module: None, dlg: None, backdrop: None, save: None, saves: None, ini: None, steps: Vec::new(), bic_out: None, seed: 1, clicks: 0, intro: Default::default(), sound: false, debug_menus: false, texture_pack: None, client: None, redeemed_pack: None, no_update: false }
    }
}

fn parse(raw: &[String]) -> Result<Args, String> {
    let mut args = Args::new(tsl_render::discover_install().unwrap_or_default());
    let mut it = raw.iter();
    let value = |it: &mut std::slice::Iter<String>, what: &str| it.next().cloned().ok_or_else(|| format!("{what} needs a value"));
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--gui" => {}
            "--game" => args.game = PathBuf::from(value(&mut it, "--game")?),
            "--screenshot" => args.screenshot = Some(PathBuf::from(value(&mut it, "--screenshot")?)),
            "--size" => {
                let text = value(&mut it, "--size")?;
                let (w, h) = text.split_once(['x', 'X']).ok_or("--size wants WxH")?;
                args.width = w.parse().map_err(|e| format!("--size: {e}"))?;
                args.height = h.parse().map_err(|e| format!("--size: {e}"))?;
            }
            "--mouse" => {
                let text = value(&mut it, "--mouse")?;
                let (x, y) = text.split_once(',').ok_or("--mouse wants X,Y")?;
                args.mouse = Some((x.trim().parse().map_err(|e| format!("--mouse: {e}"))?, y.trim().parse().map_err(|e| format!("--mouse: {e}"))?));
            }
            "--key" => {
                let name = value(&mut it, "--key")?;
                args.keys.push(key_named(&name).ok_or_else(|| format!("--key: no key {name}"))?);
            }
            "--module" => args.module = Some(value(&mut it, "--module")?.to_ascii_lowercase()),
            "--dlg" => args.dlg = Some(value(&mut it, "--dlg")?.to_ascii_lowercase()),
            "--backdrop" => args.backdrop = Some(value(&mut it, "--backdrop")?.to_ascii_lowercase()),
            "--save" => args.save = Some(PathBuf::from(value(&mut it, "--save")?)),
            "--saves" => args.saves = Some(PathBuf::from(value(&mut it, "--saves")?)),
            "--ini" => args.ini = Some(PathBuf::from(value(&mut it, "--ini")?)),
            "--steps" => args.steps.extend(value(&mut it, "--steps")?.split(';').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)),
            "--bic-out" => args.bic_out = Some(PathBuf::from(value(&mut it, "--bic-out")?)),
            "--seed" => args.seed = value(&mut it, "--seed")?.parse().map_err(|e| format!("--seed: {e}"))?,
            "--click" => args.clicks += 1,
            "--sound" => args.sound = true,
            "--debug-menus" => args.debug_menus = true,
            "--texture-pack" => args.texture_pack = Some(value(&mut it, "--texture-pack")?),
            "--client" => {
                let text = value(&mut it, "--client")?;
                args.client = Some(crate::playsim::ClientMode::parse(&text).ok_or_else(|| format!("--client wants match or messages, got {text}"))?);
            }
            "--redeemed-pack" => args.redeemed_pack = Some(PathBuf::from(value(&mut it, "--redeemed-pack")?)),
            "--no-update" => args.no_update = true,
            a if args.intro.take(a, &mut it)? => {}
            "-h" | "--help" => return Err(String::new()),
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            other => args.screen = Some(other.to_ascii_lowercase()),
        }
    }
    if !(1..=4096).contains(&args.width) || !(1..=4096).contains(&args.height) {
        return Err("--size out of range".into());
    }
    // The client the game this menu starts is drawn by: --client, else TSL_CLIENT (main.rs reads them the same way);
    // the menu has no server, so it only hands the choice on (newgame.rs `Passed`).
    let from = if args.client.is_some() { "--client" } else { "TSL_CLIENT" };
    if args.client.is_none()
        && let Ok(v) = std::env::var("TSL_CLIENT")
        && !v.trim().is_empty()
    {
        args.client = Some(crate::playsim::ClientMode::parse(&v).ok_or_else(|| format!("TSL_CLIENT wants match or messages, got {v}"))?);
    }
    if let Some(c) = args.client {
        println!("menu: the game this menu starts is drawn by the {} client (from {from}): passed on as --client {}", c.name(), c.name());
    }
    Ok(args)
}

/// `redemption --gui...`.
pub fn main(raw: &[String]) -> Result<(), String> {
    let mut args = match parse(raw) {
        Ok(a) => a,
        Err(e) => {
            return Err(if e.is_empty() { USAGE.to_string() } else { format!("{e}\n\n{USAGE}") });
        }
    };
    if !tsl_render::has_game_data(&args.game) {
        if args.screenshot.is_none()
            && let Some(picked) = tsl_render::pick_install_interactive()
        {
            args.game = picked;
        }
        if !tsl_render::has_game_data(&args.game) {
            return Err(
                "Could not find a Star Wars: Knights of the Old Republic II installation (chitin.key).\n\n\
                 Project Redemption requires your own lawful Steam, GOG, or retail copy of KOTOR II.\n\
                 Install KOTOR II, then double-click redemption.exe again (or launch with --game \"C:\\Path\\To\\KOTOR II\")."
                    .to_string(),
            );
        }
    }
    if args.screenshot.is_none() && args.ini.is_none() {
        args.ini = Some(crate::default_user_ini_path(&args.game));
    }
    if args.sound
        && let Err(e) = crate::ui_audio::install(&args.game, None)
    {
        eprintln!("warning: --sound: {e}; staying silent");
    }
    // BeginIntro's movies come before the main menu.
    if matches!(args.screen.as_deref(), None | Some("mainmenu")) {
        crate::intro::run(&args.game, &args.intro, args.screenshot.is_some(), (args.width, args.height))?;
    }
    let mut gui = Gui::new(&args)?;
    if args.screenshot.is_none()
        && !args.no_update
        && matches!(args.screen.as_deref(), None | Some("mainmenu"))
        && crate::client_options::load_auto_update_pref(args.ini.as_deref()).unwrap_or(true)
        && crate::updater::should_auto_check_on_startup()
    {
        gui.update_check = Some(crate::updater::BackgroundCheck::spawn());
    }
    if let Some((x, y)) = args.mouse {
        gui.mouse_move(x, y).map_err(|e| e.to_string())?;
        match gui.hover() {
            Some((_, tag)) => println!("the mouse at ({x}, {y}) is over {tag}"),
            None => println!("the mouse at ({x}, {y}) is over nothing"),
        }
    }
    // The main menu's buttons wait for its sixth Draw (gui_mainmenu.rs `Gate`): headless input comes after it, as a
    // player's does.
    let draws = gui.main_menu.as_ref().map_or(0, gui_mainmenu::Gate::draws_to_open);
    for _ in 0..draws {
        gui.frame(0.0).map_err(|e| e.to_string())?;
    }
    for _ in 0..args.clicks {
        gui.click(true);
        if let Some(tag) = gui.click(false) {
            println!("clicked {tag}");
        }
    }
    for &key in &args.keys {
        gui.key(key).map_err(|e| e.to_string())?;
    }
    for step in &args.steps {
        gui.step(step)?;
    }
    let mut gui = match &args.screenshot {
        Some(path) => {
            screenshot(&mut gui, path)?;
            gui
        }
        None => run_window_gui(gui)?,
    };
    if gui.hot_reload_exit {
        tsl_render::winit_loop::close_window();
        crate::ui_audio::stop_menu_music();
        return Ok(());
    }
    if let Some(offer) = gui.pending_update.take() {
        tsl_render::winit_loop::close_window();
        crate::ui_audio::stop_menu_music();
        println!("updater: launching self-update to {}", offer.remote_tag);
        if let Err(e) = crate::updater::launch_self_update(&offer) {
            eprintln!("updater: {e}");
            tsl_render::show_error_dialog("Project Redemption -- Update Failed", &e);
        }
        return Ok(());
    }
    // A game started from here that ended by its game over's Main Menu (newgame.rs `MAIN_MENU_EXIT`): the game's client main loop
    // destroys the server and shows the main menu (DisplayMainMenu(0), which starts the menu music) in the same process
    // here the game was a process of its own, so this process shows the main menu again, and what is picked on it starts the next game.
    loop {
        let mut to_menu = false;
        // The Movies menu: an entry started a movie; it plays in a window of its own
        // and the menu comes back as it was (headless, the request is only logged above).
        while let Some(name) = gui.take_movie() {
            if args.screenshot.is_some() {
                break;
            }
            let items = vec![crate::movie_player::Item { name, skippable: crate::gui_titlemovies::PLAYS_SKIPPABLE }];
            let audio = crate::movie_player::Audio::Device(crate::movie::movie_gain(&args.game, None));
            crate::movie_player::play_window(&args.game, items, audio, (args.width, args.height), false)?.print();
            // the engine stays on the Movies screen, whose Close starts the menu music again; the viewer comes back to a new main
            // menu, so the music starts here (a decision of the viewer, logged as the event's).
            crate::ui_audio::menu_event(MenuEvent::MoviesClosed);
            gui = run_window_gui(Gui::new(&args)?)?;
            if gui.hot_reload_exit {
                tsl_render::winit_loop::close_window();
                crate::ui_audio::stop_menu_music();
                return Ok(());
            }
        }
        let will_launch_coop_guest = args.screenshot.is_none()
            && (gui.coop_join.is_some()
                || (gui.chargen().and_then(|c| c.bic.as_ref()).is_some()
                    && gui.coop_join_chargen.is_some()));
        // Keep the single OS window open seamlessly across in-process Menu <-> Chargen <-> Game
        // launches (Entry #84). Close the menu window only when handing off to a subprocess guest.
        if will_launch_coop_guest {
            tsl_render::winit_loop::close_window();
        }
        // Silence menu/load audio before starting gameplay so main menu music never bleeds over
        // the launched game (returning to the menu below reinstalls `ui_audio` and restarts it).
        if args.screenshot.is_none()
            && (gui.chargen().and_then(|c| c.bic.as_ref()).is_some()
                || gui.module_start.is_some()
                || gui.loaded.is_some()
                || gui.coop_join.is_some())
        {
            crate::ui_audio::stop_menu_music();
        }
        // The new game's "Play": the character file, and (from the window) the game started with it.
        let passed = args.passed(gui.active_redeemed_pack());
        if let Some(bic) = gui.chargen().and_then(|c| c.bic.clone()) {
            if let Some((address, name, password)) = gui.coop_join_chargen.take() {
                // Guest finished Character Creation right after clicking Join on a solo/new-game host:
                // save `guest.bic` and launch straight into the host's live game (fresh download in case
                // the host progressed while the guest was in Character Creation).
                let bic_path = crate::coop::guest_bic_path();
                if let Some(dir) = bic_path.parent() {
                    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                }
                std::fs::write(&bic_path, &bic).map_err(|e| format!("{}: {e}", bic_path.display()))?;
                println!("coop: wrote guest character {} ({} bytes); joining {address}", bic_path.display(), bic.len());
                if args.screenshot.is_none() {
                    to_menu |= crate::newgame::start_coop_guest(&args.game, &address, &name, &password, None, Some(&bic_path), args.width, args.height, &passed)?;
                } else {
                    println!("menu: the guest's process would be: redemption {}", crate::newgame::describe(&crate::newgame::coop_guest_args(&args.game, &address, &name, &password, None, Some(&bic_path), args.width, args.height, &passed)));
                }
            } else {
                let out = args.bic_out.clone().unwrap_or_else(|| std::env::temp_dir().join("tsl-newgame.bic"));
                std::fs::write(&out, &bic).map_err(|e| format!("{}: {e}", out.display()))?;
                println!("wrote the character file {} ({} bytes)", out.display(), bic.len());
                if let Some((config, name)) = gui.coop_host_new.take() {
                    // Co-op's Host a New Game: start 001ebo from the new character, hosting co-op.
                    let mut game_args = crate::newgame::new_game_args(&args.game, &out, args.width, args.height, &passed);
                    game_args.extend(crate::newgame::coop_host_args(&config, &name));
                    if args.screenshot.is_none() {
                        to_menu |= crate::newgame::run_args(game_args)?;
                    } else {
                        println!("menu: the game's process would be: redemption {}", crate::newgame::describe(&game_args));
                    }
                } else if args.screenshot.is_none() {
                    to_menu |= crate::newgame::start(&args.game, &out, args.width, args.height, &passed)?;
                } else {
                    println!("the start: redemption --bic {} --play --scripts", out.display());
                    println!("menu: the game's process would be: redemption {}", crate::newgame::describe(&crate::newgame::new_game_args(&args.game, &out, args.width, args.height, &passed)));
                }
            }
        }
        // The developer warp's module (or the Load Module menu's): started in a process of its own, as a new game is.
        if let Some(module) = gui.module_start.clone() {
            if args.screenshot.is_none() {
                to_menu |= crate::newgame::start_module(&args.game, &module, args.width, args.height, &passed)?;
            } else {
                println!("the start: redemption {module} --play --scripts");
                println!("menu: the game's process would be: redemption {}", crate::newgame::describe(&crate::newgame::module_args(&args.game, &module, args.width, args.height, &passed)));
            }
        }
        // The main menu's Load Game: the slot picked, the game started from it.
        if let Some(slot) = gui.loaded.clone() {
            let saves = gui.saves.clone();
            if let Some((config, name)) = gui.coop_host.take() {
                // Co-op's Host from Save: the same game, hosting (coop.rs).
                let mut game_args = crate::newgame::slot_args(&args.game, &slot, &saves, args.width, args.height, &passed);
                game_args.extend(crate::newgame::coop_host_args(&config, &name));
                if args.screenshot.is_none() {
                    to_menu |= crate::newgame::run_args(game_args)?;
                } else {
                    println!("menu: the game's process would be: redemption {}", crate::newgame::describe(&game_args));
                }
            } else if args.screenshot.is_none() {
                to_menu |= crate::newgame::start_slot(&args.game, &slot, &saves, args.width, args.height, &passed)?;
            } else {
                println!("the start: redemption --save {} --saves {} --play --scripts", slot.display(), saves.display());
                println!("menu: the game's process would be: redemption {}", crate::newgame::describe(&crate::newgame::slot_args(&args.game, &slot, &saves, args.width, args.height, &passed)));
            }
        }
        // The Co-op screen's Join a Game: the host's game (downloaded by the screen) played as a guest.
        if let Some((address, name, password, save, bic)) = gui.coop_join.take() {
            if args.screenshot.is_none() {
                to_menu |= crate::newgame::start_coop_guest(&args.game, &address, &name, &password, Some(&save), bic.as_deref(), args.width, args.height, &passed)?;
            } else {
                println!("menu: the guest's process would be: redemption {}", crate::newgame::describe(&crate::newgame::coop_guest_args(&args.game, &address, &name, &password, Some(&save), bic.as_deref(), args.width, args.height, &passed)));
            }
        }
        if !to_menu {
            tsl_render::winit_loop::close_window();
            return Ok(());
        }
        // Reinstall menu audio after returning from an in-process game session so Main Menu music
        // (`Gui::new` -> `MenuEvent::DisplayMainMenu`) and UI click SFX play cleanly on return.
        if args.sound
            && let Err(e) = crate::ui_audio::install(&args.game, None)
        {
            eprintln!("warning: --sound: {e}; staying silent");
        }
        args.screen = Some("mainmenu".to_string());
        gui = run_window_gui(Gui::new(&args)?)?;
        if gui.hot_reload_exit {
            tsl_render::winit_loop::close_window();
            crate::ui_audio::stop_menu_music();
            return Ok(());
        }
    }
}

/// BeginIntro's legal screen in a window of its own (about 2.5 s).
pub(crate) fn run_legal(game: &Path, width: u32, height: u32) -> Result<(), String> {
    let mut world = Gui::world(game, None, width, height)?;
    let p = crate::gui_legal::build(&mut world).map_err(stop)?;
    let mut gui = Gui::with(world, vec![p], Vec::new(), Kind::Plain, width, height);
    gui.legal = Some((p, crate::gui_legal::Timeline::default()));
    gui.game = game.to_path_buf();
    run_window_gui(gui).map(|_| ())
}

/// The screen in a window until it's done; the GUI back.
fn run_window_gui(mut gui: Gui) -> Result<Gui, String> {
    gui.window_double_rule();
    let mut app = App { gui, instance: tsl_render::gpu::preferred_wgpu_instance(), window: None, active: None, cursor_up: None, cursor_down: None, cursor_pressed: false, minimized: false, gpu_retry_at: None, last: std::time::Instant::now(), hot_reload_last_poll: std::time::Instant::now() };
    tsl_render::winit_loop::run(&mut app)?;
    Ok(app.gui)
}

/// The screen in a window until Esc, the window closing or the conversation ending.
pub(crate) fn run_window(mut gui: Gui, next: Option<Box<dyn FnMut(usize) -> Option<Node>>>) -> Result<(), String> {
    if next.is_some() {
        gui.next = next;
    }
    gui.window_double_rule();
    let mut app = App { gui, instance: tsl_render::gpu::preferred_wgpu_instance(), window: None, active: None, cursor_up: None, cursor_down: None, cursor_pressed: false, minimized: false, gpu_retry_at: None, last: std::time::Instant::now(), hot_reload_last_poll: std::time::Instant::now() };
    tsl_render::winit_loop::run(&mut app)
}

fn screenshot(gui: &mut Gui, path: &Path) -> Result<(), String> {
    let (width, height) = (gui.width, gui.height);
    let instance = tsl_render::gpu::preferred_wgpu_instance();
    let (mut renderer, _, _, _) = pollster::block_on(Renderer::new(&instance, None, Some(TARGET_FORMAT)))?;
    let draws = gui.frame(0.0).map_err(|e| e.to_string())?;
    if std::env::var_os("TSL_GUI_DRAWS").is_some() {
        for d in &draws {
            match d {
                Draw::Text { string, alpha } => println!("text {:?} at {:?} size {:?} font {} alpha {alpha}", String::from_utf8_lossy(&string.text), string.position, string.size, String::from_utf8_lossy(&string.font)),
                other => println!("{other:?}"),
            }
        }
    }
    let target = renderer.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("gui screenshot"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: TARGET_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let logo_verts = gui.redeemed_arcade_logo_vertices();
    renderer.draw_over_with_extra(&mut gui.world.host, &draws, &logo_verts, &view, (width, height), (width, height), true, 1.0);
    let row = (width * 4).div_ceil(256) * 256;
    let buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor { label: Some("gui readback"), size: (row * height) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut encoder = renderer.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: &target, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(height) } },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    renderer.queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    renderer.device.poll(wgpu::PollType::Wait).map_err(|e| format!("GPU poll: {e}"))?;
    let mapped = slice.get_mapped_range();
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height as usize {
        pixels.extend_from_slice(&mapped[y * row as usize..][..(width * 4) as usize]);
    }
    drop(mapped);
    for px in pixels.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    tsl_render::gpu::write_png(path, width, height, &pixels)?;
    let texts = draws.iter().filter(|d| matches!(d, Draw::Text { .. })).count();
    let images = draws.iter().filter(|d| matches!(d, Draw::Image { .. })).count();
    println!("wrote {} ({width}x{height}: {images} images, {texts} texts)", path.display());
    Ok(())
}

struct Active {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    device_lost: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

fn load_gui_cursor(host: &mut ResHost, event_loop: &ActiveEventLoop, name: &str) -> Option<winit::window::CustomCursor> {
    let loaded = host.texture(name)?;
    let (w, h) = (loaded.texture.width, loaded.texture.height);
    if w == 0 || h == 0 {
        return None;
    }
    let bottom_up = loaded.texture.rgba(0, 0).ok()?;
    let row = (w as usize) * 4;
    if bottom_up.len() < row * (h as usize) {
        return None;
    }
    let rgba: Vec<u8> = bottom_up[..row * (h as usize)].chunks_exact(row).rev().flatten().copied().collect();
    let (hot_x, hot_y) = (1.min(w - 1) as u16, 1.min(h - 1) as u16);
    let source = winit::window::CustomCursor::from_rgba(rgba, w as u16, h as u16, hot_x, hot_y).ok()?;
    Some(event_loop.create_custom_cursor(source))
}

struct App {
    gui: Gui,
    instance: wgpu::Instance,
    window: Option<Arc<Window>>,
    active: Option<Active>,
    cursor_up: Option<winit::window::CustomCursor>,
    cursor_down: Option<winit::window::CustomCursor>,
    cursor_pressed: bool,
    minimized: bool,
    gpu_retry_at: Option<std::time::Instant>,
    last: std::time::Instant,
    hot_reload_last_poll: std::time::Instant,
}

impl App {
    /// Polls for `.pr_hot_reload_request` every `0.5 s` while sitting on the Main Menu.
    /// Defers cleanly if Character Creation or a standalone dialog window is active so user
    /// progress is never lost; otherwise writes `{"mode":"menu","args":[...]}` and exits cleanly.
    fn poll_hot_reload(&mut self) -> bool {
        if self.gui.hot_reload_exit {
            return true;
        }
        if self.hot_reload_last_poll.elapsed() < tsl_render::hot_reload::POLL_INTERVAL {
            return false;
        }
        self.hot_reload_last_poll = std::time::Instant::now();
        let Some(req_path) = tsl_render::hot_reload::find_request() else {
            return false;
        };
        let sentinel_dir = req_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let defer_reason: Option<&'static str> = if self.gui.pending_update.is_some() {
            Some("self-update handoff pending")
        } else if self.gui.movie.is_some() {
            Some("movie playback pending")
        } else if matches!(self.gui.kind, Kind::Chargen(_)) {
            Some("character creation in progress")
        } else if matches!(self.gui.kind, Kind::Dialog(_)) {
            Some("standalone dialog window active")
        } else {
            None
        };
        if let Some(reason) = defer_reason {
            eprintln!("hot-reload: deferred ({reason})");
            tsl_render::hot_reload::remove_request(&req_path);
            let _ = tsl_render::hot_reload::write_ready(
                &sentinel_dir,
                &tsl_render::hot_reload::ReadyPayload::Deferred { reason: reason.to_string() },
            );
            return false;
        }
        let launch_args: Vec<String> = std::env::args().skip(1).collect();
        tsl_render::hot_reload::remove_request(&req_path);
        let payload = tsl_render::hot_reload::ReadyPayload::Menu { args: launch_args };
        if let Err(e) = tsl_render::hot_reload::write_ready(&sentinel_dir, &payload) {
            eprintln!("hot-reload: failed to write menu ready receipt: {e}");
            return false;
        }
        println!("hot-reload: main menu exiting cleanly for update");
        self.gui.hot_reload_exit = true;
        true
    }

    fn init_gpu(&mut self, window: Arc<Window>) -> Result<(), String> {
        self.instance = tsl_render::gpu::preferred_wgpu_instance();
        let surface = self.instance.create_surface(window.clone()).map_err(|e| e.to_string())?;
        // Pick adapter + surface format from the SAME adapter (avoids dual-GPU format mismatch).
        let (renderer, _, caps_format, device_lost) = pollster::block_on(Renderer::new(&self.instance, Some(&surface), None))?;
        let size = window.inner_size();
        self.minimized = size.width == 0 || size.height == 0;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: caps_format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        if !self.minimized {
            surface.configure(&renderer.device, &config);
        }
        self.active = Some(Active { window, surface, config, renderer, device_lost });
        self.gpu_retry_at = None;
        Ok(())
    }

    fn ensure_gpu(&mut self) -> bool {
        if self.active.as_ref().is_some_and(|a| a.device_lost.load(std::sync::atomic::Ordering::Relaxed)) {
            eprintln!("gui gpu: device lost (driver update or reset); recreating renderer...");
            self.active = None;
            self.gpu_retry_at = Some(std::time::Instant::now());
        }
        if self.active.is_none()
            && let Some(window) = self.window.clone()
        {
            if self.gpu_retry_at.is_some_and(|t| std::time::Instant::now() < t) {
                return false;
            }
            match self.init_gpu(window) {
                Ok(()) => println!("gui gpu: renderer recreated cleanly"),
                Err(e) => {
                    eprintln!("gui gpu: recovery pending: {e}");
                    self.gpu_retry_at = Some(std::time::Instant::now() + std::time::Duration::from_millis(250));
                    return false;
                }
            }
        }
        self.active.is_some() && !self.minimized
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.active.is_some() || self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes().with_title("Project Redemption -- GUI").with_resizable(false).with_inner_size(winit::dpi::PhysicalSize::new(self.gui.width, self.gui.height));
        self.cursor_up = load_gui_cursor(&mut self.gui.world.host, event_loop, "gui_mp_defaultu");
        self.cursor_down = load_gui_cursor(&mut self.gui.world.host, event_loop, "gui_mp_defaultd");
        let window = match tsl_render::winit_loop::window(event_loop, attributes) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("error: {e}");
                event_loop.exit();
                return;
            }
        };
        if let Some(c) = self.cursor_up.clone() {
            window.set_cursor_visible(true);
            window.set_cursor(winit::window::Cursor::Custom(c));
        }
        self.window = Some(window.clone());
        if let Err(e) = self.init_gpu(window) {
            eprintln!("error: {e}");
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed
                    && let PhysicalKey::Code(code) = event.physical_key
                {
                    // Escape ends the viewer, but where a screen takes it: a new game's or a level up's box (a message
                    // box answers back, the feats pop-up stays up: gui_chargen.rs `key`).
                    let chargen_box = matches!(&self.gui.kind, Kind::Chargen(c) if c.modal_up());
                    if code == KeyCode::Escape && !chargen_box && !matches!(self.gui.kind, Kind::SaveLoad(_) | Kind::Options(_) | Kind::Pazaak(_) | Kind::Trade(_) | Kind::Menu(_)) && self.gui.movies.is_none() && self.gui.front.is_none() && self.gui.dev_modules.is_none() {
                        event_loop.exit();
                    } else {
                        if let Err(e) = self.gui.key(code) {
                            eprintln!("key: {e}");
                        }
                        // Characters for an edit box (the new game's name).
                        if let Some(text) = &event.text
                            && !text.chars().any(char::is_control)
                            && let Err(e) = self.gui.typed(text)
                        {
                            eprintln!("typed: {e}");
                        }
                    }
                }
            }
            WindowEvent::Resized(size) => {
                self.minimized = size.width == 0 || size.height == 0;
                if !self.minimized
                    && let Some(a) = &mut self.active
                    && !a.device_lost.load(std::sync::atomic::Ordering::Relaxed)
                {
                    a.config.width = size.width;
                    a.config.height = size.height;
                    a.surface.configure(&a.renderer.device, &a.config);
                    println!("window: {}x{} (the GUI's {}x{} is scaled onto it)", size.width, size.height, self.gui.width, self.gui.height);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let window = self.active.as_ref().map_or((self.gui.width, self.gui.height), |a| (a.config.width, a.config.height));
                if let Some(line) = self.gui.window_cursor(position.x, position.y, window) {
                    println!("{line}");
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let down = state == ElementState::Pressed;
                if button == winit::event::MouseButton::Left
                    && self.cursor_pressed != down
                    && let Some(window) = self.window.as_ref()
                {
                    self.cursor_pressed = down;
                    if let Some(c) = if down { self.cursor_down.clone().or_else(|| self.cursor_up.clone()) } else { self.cursor_up.clone() } {
                        window.set_cursor(winit::window::Cursor::Custom(c));
                    }
                }
                if let Some(tag) = self.gui.mouse_button(mouse::Button::of(button), down) {
                    println!("clicked {tag}");
                }
            }
            WindowEvent::MouseWheel { delta, .. } => self.gui.wheel(mouse::wheel_distance(delta)),
            WindowEvent::RedrawRequested => {
                if self.gui.done || self.gui.movie.is_some() {
                    event_loop.exit();
                    return;
                }
                // The Resolution screen's choice: the window takes the mode's size, as --play's does
                // . A windowed size, not a display
                // mode switch.
                if let Some(d) = self.gui.take_display() {
                    if let Some(a) = &self.active {
                        let answer = a.window.request_inner_size(winit::dpi::PhysicalSize::new(d.width, d.height));
                        println!("window: display {}x{} @ {} Hz asked of the window (answer {answer:?}; the refresh rate is not ours to set)", d.width, d.height, d.refresh);
                    }
                }
                // Clock rule (frame_clock.rs): --gui's window runs the game's wall clock.
                let dt = self.last.elapsed().as_secs_f32().min(0.1);
                self.last = std::time::Instant::now();
                let draws = match self.gui.frame(dt) {
                    Ok(d) => d,
                    Err(e) => {
                        eprintln!("GUI frame: {e}");
                        event_loop.exit();
                        return;
                    }
                };
                if !self.ensure_gpu() {
                    return;
                }
                let Some(a) = &mut self.active else { return };
                let frame = match a.surface.get_current_texture() {
                    Ok(f) => f,
                    Err(wgpu::SurfaceError::Outdated) => {
                        let size = a.window.inner_size();
                        if size.width > 0 && size.height > 0 {
                            a.config.width = size.width;
                            a.config.height = size.height;
                            a.surface.configure(&a.renderer.device, &a.config);
                        }
                        return;
                    }
                    Err(wgpu::SurfaceError::Timeout) => return,
                    Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::OutOfMemory | wgpu::SurfaceError::Other) => {
                        a.device_lost.store(true, std::sync::atomic::Ordering::Relaxed);
                        return;
                    }
                };
                let view = frame.texture.create_view(&Default::default());
                let logo_verts = self.gui.redeemed_arcade_logo_vertices();
                // The GUI's pixels scaled onto the surface (the window may have the size of a mode chosen since).
                a.renderer.draw_over_with_extra(&mut self.gui.world.host, &draws, &logo_verts, &view, (self.gui.width, self.gui.height), (a.config.width, a.config.height), true, 1.0);
                frame.present();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.poll_hot_reload() {
            event_loop.exit();
            return;
        }
        if let Some(window) = self.active.as_ref().map(|a| &a.window).or(self.window.as_ref()) {
            window.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use tsl_gui::mem::Host;
    use tsl_gui::world::Mem;

    #[test]
    fn the_main_menus_buttons_wait_for_its_sixth_draw() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut gui = super::Gui::new(&super::Args::new(game)).expect("gui");
        for tag in ["BTN_LOADGAME", "BTN_MOVIES", "BTN_EXIT"] {
            gui.step(&format!("click={tag}")).expect(tag);
        }
        assert!(matches!(gui.kind, super::Kind::Plain) && gui.movies.is_none() && !gui.done);
        for _ in 0..5 {
            gui.frame(0.0).expect("frame");
        }
        gui.step("click=BTN_LOADGAME").expect("load");
        assert!(matches!(gui.kind, super::Kind::Plain), "five Draws are not enough");
        gui.frame(0.0).expect("the sixth");
        assert!(gui.main_menu.as_ref().is_some_and(|g| g.ready));
        gui.step("click=BTN_LOADGAME").expect("load");
        assert!(matches!(gui.kind, super::Kind::SaveLoad(_)));
        assert!(gui.main_menu.as_ref().is_some_and(|g| g.removing && g.leaving));
        gui.step("click=BTN_BACK").expect("back");
        assert!(matches!(gui.kind, super::Kind::Plain));
        let g = gui.main_menu.clone().expect("gate");
        assert_eq!((g.frames, g.ready, g.removing, g.cached), (0, false, false, 1));
        for _ in 0..6 {
            gui.frame(0.0).expect("frame");
        }
        gui.step("click=BTN_MOVIES").expect("movies");
        assert!(gui.movies.is_some());
        gui.step("click=BTN_BACK").expect("back");
        assert!(gui.movies.is_none() && !gui.done);
        gui.step("click=BTN_EXIT").expect("exit");
        assert!(gui.done);
    }

    /// The main menu's New Game waits for the gate as Options does; then the class selection is the
    /// front screen and the new game's screens have the window. Its Back brings the window's own main
    /// menu back with a gate that counts again, and New Game works a second time.
    #[test]
    fn the_main_menus_new_game_opens_the_class_selection_and_back_returns() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut gui = super::Gui::new(&super::Args::new(game)).expect("gui");
        gui.step("click=BTN_NEWGAME").expect("too early");
        assert!(matches!(gui.kind, super::Kind::Plain), "New Game answers nothing before the sixth Draw");
        for _ in 0..6 {
            gui.frame(0.0).expect("frame");
        }
        let menu_panels = gui.panels.clone();
        gui.step("click=BTN_NEWGAME").expect("new game");
        match &gui.kind {
            super::Kind::Chargen(c) => assert_eq!(c.front(), Some(super::gui_chargen::Kind::ClassSel)),
            _ => panic!("New Game did not open the class selection"),
        }
        assert!(!gui.done && gui.underneath == menu_panels && gui.panels.is_empty());
        gui.frame(0.0).expect("the class selection draws");
        gui.step("click=BTN_BACK").expect("back");
        assert!(matches!(gui.kind, super::Kind::Plain) && gui.panels == menu_panels && gui.underneath.is_empty() && !gui.done);
        let g = gui.main_menu.clone().expect("gate");
        assert_eq!((g.frames, g.ready, g.removing), (0, false, false));
        assert!(gui.controls.iter().any(|t| t.0 == "BTN_LOADGAME"));
        for _ in 0..6 {
            gui.frame(0.0).expect("frame");
        }
        gui.step("click=BTN_NEWGAME").expect("new game again");
        assert!(matches!(&gui.kind, super::Kind::Chargen(c) if c.front() == Some(super::gui_chargen::Kind::ClassSel)));
        // The class picked and the quick character played: the window is done with a character file.
        for tag in ["BTN_SEL3", "QUICK_CHAR_BTN"] {
            gui.step(&format!("click={tag}")).expect(tag);
        }
        assert!(matches!(gui.kind, super::Kind::Chargen(_)) && !gui.done);
    }

    #[test]
    fn the_main_menu_draws_its_buttons_and_hovers() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut gui = super::Gui::new(&super::Args::new(game)).expect("gui");
        let draws = gui.frame(0.0).expect("frame");
        let labels: Vec<String> = draws
            .iter()
            .filter_map(|d| match d {
                super::Draw::Text { string, .. } if !string.text.is_empty() => Some(String::from_utf8_lossy(&string.text).into_owned()),
                _ => None,
            })
            .collect();
        assert_eq!(labels.len(), 7, "{labels:?}");
        assert!(labels.iter().any(|l| l == "Co-op"), "{labels:?}");
        let font = gui.world.host.font("dialogfont16x16b");
        assert!(font.is_some_and(|f| f.height == 16));
        gui.mouse_move(775, 330).expect("mouse");
        assert_eq!(gui.hover().map(|h| h.1).as_deref(), Some("BTN_NEWGAME"));
    }

    fn args(game: std::path::PathBuf, screen: &str) -> super::Args {
        let mut a = super::Args::new(game);
        a.screen = Some(screen.to_string());
        a
    }

    /// A conversation from the install's 101atton.dlg: the line in the top bar, the replies
    /// numbered in the list box at the bottom, the first one highlighted; Down moves the
    /// highlight, the mouse over a reply moves it there, and a number key picks that reply
    /// and brings up what it leads to.
    #[test]
    fn the_conversation_shows_numbered_replies_and_picks_one() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut gui = super::Gui::new(&args(game, "dialog")).expect("gui");
        let texts = crate::gui_dialog::texts(&gui.frame(0.0).expect("frame"));
        assert_eq!(texts, ["1. Give him a little more time. ", "2. It's not my droid. I don't know who he belongs to.", "So is that stupid droid of yours going to come through or not?"]);
        let colour = |gui: &mut super::Gui, n: usize| {
            let draws = gui.frame(0.0).expect("frame");
            draws.iter().find_map(|d| match d {
                super::Draw::Text { string, .. } if string.text.starts_with(format!("{n}.").as_bytes()) => Some(string.color),
                _ => None,
            })
        };
        let normal = [0.1, 0.7, 0.55];
        assert_ne!(colour(&mut gui, 1), Some(normal));
        assert_eq!(colour(&mut gui, 2), Some(normal));
        gui.key(super::KeyCode::ArrowDown).expect("down");
        assert_eq!(colour(&mut gui, 1), Some(normal));
        assert_ne!(colour(&mut gui, 2), Some(normal));
        gui.mouse_move(200, 630).expect("mouse");
        assert_ne!(colour(&mut gui, 1), Some(normal));
        gui.key(super::KeyCode::Digit2).expect("2");
        let texts = crate::gui_dialog::texts(&gui.frame(0.0).expect("frame"));
        assert_eq!(texts.len(), 1, "{texts:?}");
        assert!(texts[0].starts_with("Well, I'm beginning to think"), "{texts:?}");
    }

    /// The computer terminal's window over 200_info_term.dlg (ConversationType 1): the first line in LB_MESSAGE
    /// the skill read-outs of UpdateSkills (here all 0), then, after the
    /// line is accepted, the numbered replies in LB_REPLIES and the next line in LB_MESSAGE.
    #[test]
    fn the_computer_window_shows_the_line_the_skills_and_numbered_replies() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut a = args(game, "computer");
        a.dlg = Some("200_info_term".into());
        let mut gui = super::Gui::new(&a).expect("gui");
        let texts = crate::gui_dialog::texts(&gui.frame(0.0).expect("frame"));
        assert!(texts.iter().any(|t| t.contains("INFORMATION TERMINAL") || t.to_ascii_uppercase().contains("INFORMATION TERMINAL")), "{texts:?}");
        for label in ["Computer Skill", "Repair Skill", "Computer Spikes", "Repair Parts"] {
            assert!(texts.iter().any(|t| t.eq_ignore_ascii_case(label)), "{label} in {texts:?}");
        }
        // The line has no replies: an accept goes on to the destinations' menu with its numbered replies.
        gui.key(super::KeyCode::Enter).expect("accept");
        gui.key(super::KeyCode::Enter).expect("accept");
        let texts = crate::gui_dialog::texts(&gui.frame(0.0).expect("frame"));
        assert!(texts.iter().any(|t| t.starts_with("1. ")), "{texts:?}");
        assert!(texts.iter().any(|t| t.starts_with("5. Log out")), "{texts:?}");
    }

    /// The talk table's tokens as ParseStr substitutes them, the player's from `Player`.
    #[test]
    fn tokens_are_substituted_as_the_talk_table_does() {
        let Some(game) = tsl_render::steam_install() else { return };
        let gui = super::Gui::new(&args(game, "dialog")).expect("gui");
        let host = &gui.world.host;
        let talk = |s: u32| host.talk(s);
        let mut tokens = crate::gui_dialog::StandaloneTokens { player: &gui.player, table: &gui.tokens, tlk: &talk };
        let text = crate::gui_dialog::substitute(b"<FullName>, <FirstName>: a <boy/girl>{comment} <<3 <Nope>", &mut tokens);
        let girl = String::from_utf8_lossy(&host.talk(32084)).into_owned();
        assert_eq!(String::from_utf8_lossy(&text), format!("Meetra Surik, Meetra: a {girl} <3 <UNRECOGNIZED TOKEN>"));
    }

    /// The HUD: mipc28x6_p's controls loaded group by group, the party's portraits at the
    /// bottom right edge of a widescreen window (anchor 1) and the action queue centred
    /// (anchor 4); the leader's portrait drawn.
    #[test]
    fn the_hud_anchors_its_groups_to_the_widescreen_edges() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut gui = super::Gui::new(&args(game, "hud")).expect("gui");
        let ext = |gui: &mut super::Gui, tag: &str| {
            let c = gui.controls.iter().find(|c| c.0 == tag).map(|c| c.2).expect(tag);
            let p = gui.panels[0];
            [gui.world.ri32(p + 4).unwrap() + gui.world.ri32(c + 4).unwrap(), gui.world.ri32(c + 0xc).unwrap()]
        };
        let [x, w] = ext(&mut gui, "LBL_CHAR1");
        assert!(x + w > 1200 && x + w <= 1280, "{x} {w}");
        let [x, w] = ext(&mut gui, "LBL_QUEUE0");
        assert!(x > 400 && x + w < 880, "{x} {w}");
        let draws = gui.frame(0.0).expect("frame");
        assert!(draws.iter().any(|d| matches!(d, super::Draw::Image { name, .. } if name == b"po_pfhc06")));
    }

    /// The load screen: the module's picture as the background and a hint.
    #[test]
    fn the_load_screen_shows_the_module_picture_and_a_hint() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut gui = super::Gui::new(&args(game, "load")).expect("gui");
        let draws = gui.frame(0.0).expect("frame");
        assert!(draws.iter().any(|d| matches!(d, super::Draw::Image { name, .. } if name.eq_ignore_ascii_case(b"load_203tel"))));
        assert!(crate::gui_dialog::texts(&draws).iter().any(|t| t.contains("Journal")));
    }
    /// The developer switch (gui_debug.rs): off, the main menu keeps BTN_WARP hidden and
    /// the debug screens are unknown names; on, BTN_WARP opens the module list, Escape is its Back (the buttons come
    /// back) and a row starts the module as does (the viewer ends with the module to start).
    #[test]
    fn the_developer_module_list_needs_the_switch() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut off = super::Gui::new(&super::Args::new(game.clone())).expect("gui");
        for _ in 0..6 {
            off.frame(0.0).expect("frame");
        }
        assert!(off.step("click=BTN_WARP").is_err() && off.dev_modules.is_none() && off.module_start.is_none());
        let mut a = super::Args::new(game.clone());
        a.screen = Some("debugitems".into());
        assert!(super::Gui::new(&a).is_err(), "without the switch the debug screens are unknown names");

        let mut a = super::Args::new(game);
        a.debug_menus = true;
        let mut gui = super::Gui::new(&a).expect("gui");
        for _ in 0..6 {
            gui.frame(0.0).expect("frame");
        }
        gui.step("click=BTN_WARP").expect("warp");
        let names = gui.dev_modules.as_ref().map(|(d, m)| (d.names.len(), m.0)).expect("the list is open");
        assert!(names.0 > 10 && names.1 == 2, "{names:?}");
        // inline buttons: 0x27 then 0x2d, as the handler and the main menu as the target.
        {
            use tsl_gui::obj::control;
            use tsl_gui::world::Mem;
            let row0 = gui.controls.iter().find(|c| c.0 == "ROW0").map(|c| c.2).expect("ROW0");
            let (count, at) = (gui.world.ri32(row0 + control::EVENTS + 4).unwrap(), gui.world.r32(row0 + control::EVENTS).unwrap());
            let panel = gui.panels.first().copied().unwrap();
            let got: Vec<(u32, u32, u32)> = (0..count as u32).map(|i| (gui.world.r32(at + 12 * i + 8).unwrap(), gui.world.r32(at + 12 * i).unwrap(), gui.world.r32(at + 12 * i + 4).unwrap())).collect();
            assert_eq!(got, [(0x27, panel, 0x883560), (0x2d, panel, 0x883560)]);
        }
        // Escape is the back event: the list closes, the mode is 1 again.
        gui.key(winit::keyboard::KeyCode::Escape).expect("back");
        assert!(gui.dev_modules.is_none() && gui.module_start.is_none());
        gui.step("click=BTN_WARP").expect("warp again");
        gui.step("click=ROW1").expect("a row");
        let started = gui.module_start.clone().expect("the module to start");
        assert!(gui.done && !started.is_empty(), "{started}");
    }

    /// The debug screens behind the switch: the Create Item menu lists Back and the base items, a base item opens the
    /// sub menu for it, Back there returns to the first, and a press on an item asks the player to acquire it.
    #[test]
    fn the_debug_menus_walk_through_each_other() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut a = super::Args::new(game);
        a.debug_menus = true;
        a.screen = Some("debugitems".into());
        let mut gui = super::Gui::new(&a).expect("gui");
        assert!(gui.front.is_some());
        let count = |gui: &super::Gui| gui.front.as_ref().map_or(0, |f| f.controls().iter().filter(|c| c.0.starts_with("ROW")).count());
        assert!(count(&gui) > 100);
        // Base item 3 (ROW3): the sub menu for base item 2; Back (ROW0) shows the first menu again.
        gui.step("click=ROW3").expect("base item");
        let sub = count(&gui);
        assert!((1..100).contains(&sub), "{sub}");
        gui.step("click=ROW0").expect("back");
        assert!(count(&gui) > 100 && !gui.done);
        // The Back button of the first menu closes the screen.
        gui.step("click=ROW0").expect("close");
        assert!(gui.front.is_none() && gui.done);
    }
    /// The panel as the debug menus' constructors leave it: debug_p's LBL_BUILD reads "Build: 427", the list loops
    /// the first entry is "Back" and selected, and the panel is centred in the window (CenterPanel).
    #[test]
    fn the_debug_panel_is_built_as_the_constructors_do() {
        use tsl_gui::obj::{control, listbox, panel};
        use tsl_gui::snapshot::Class;
        let Some(game) = tsl_render::steam_install() else { return };
        let mut a = super::Args::new(game);
        a.debug_menus = true;
        a.screen = Some("debugmodules".into());
        let mut gui = super::Gui::new(&a).expect("gui");
        let f = gui.front.as_ref().expect("the screen");
        let controls = f.controls();
        let tag = |t: &str| controls.iter().find(|c| c.0 == t).map(|c| c.2).expect(t);
        let (label, list, row0) = (tag("LBL_BUILD"), tag("LB_OPTIONS"), tag("ROW0"));
        let panel_at = f.panels()[0];
        assert_eq!(crate::gui_menu::text_of(&mut gui.world, Class::Label, label), "Build: 427");
        assert_ne!(gui.world.r32(list + listbox::FLAGS).unwrap() & listbox::LOOPING, 0);
        assert_eq!(crate::gui_menu::selected(&mut gui.world, list).unwrap().map(|s| s.0), Some(0));
        assert!(!crate::gui_menu::text_of(&mut gui.world, Class::Button, row0).is_empty());
        assert_ne!(gui.world.r32(label + control::FLAGS).unwrap() & control::VISIBLE, 0);
        // Centred: the panel's extent (444 x 295 in the 800 x 600 layout) sits in the middle of the 1280 x 720 window.
        let e = gui.world.rext(panel_at + panel::EXTENT).unwrap();
        assert!((e.left * 2 + e.width - 1280).abs() <= 2 && (e.top * 2 + e.height - 720).abs() <= 2, "{e:?}");
        // The first menu's first entry reads "Back".
        let Some(game) = tsl_render::discover_install() else { return };
        let mut a = super::Args::new(game);
        a.debug_menus = true;
        a.screen = Some("debugitems".into());
        let mut gui = super::Gui::new(&a).expect("gui");
        let row0 = gui.front.as_ref().unwrap().controls().iter().find(|c| c.0 == "ROW0").map(|c| c.2).unwrap();
        assert_eq!(crate::gui_menu::text_of(&mut gui.world, Class::Button, row0), "Back");
    }

    #[test]
    fn the_factories_buttons_carry_their_events_in_order() {
        use tsl_gui::obj::control;
        use tsl_gui::world::Mem;
        let Some(game) = tsl_render::steam_install() else { return };
        // The event list of a control: its (event, target, handler) entries in registration order.
        let events = |gui: &mut super::Gui, c: u32| -> Vec<(u32, u32, u32)> {
            let count = gui.world.ri32(c + control::EVENTS + 4).unwrap();
            let at = gui.world.r32(c + control::EVENTS).unwrap();
            (0..count as u32)
                .map(|i| {
                    let e = at + 12 * i;
                    (gui.world.r32(e + 8).unwrap(), gui.world.r32(e).unwrap(), gui.world.r32(e + 4).unwrap())
                })
                .collect()
        };
        let mut a = super::Args::new(game.clone());
        a.debug_menus = true;
        a.screen = Some("debugitems".into());
        let mut gui = super::Gui::new(&a).expect("gui");
        let f = gui.front.as_ref().expect("the screen");
        let panel = f.panels()[0];
        let rows: Vec<u32> = ["ROW0", "ROW1"].iter().map(|t| f.controls().iter().find(|c| c.0 == *t).map(|c| c.2).expect(t)).collect();
        assert_eq!(events(&mut gui, rows[0]), [(0x27, panel, 0x8c2140), (0x2d, panel, 0x8c2140)]);
        assert_eq!(events(&mut gui, rows[1]), [(0x27, panel, 0x8c21a0), (0x2d, panel, 0x8c21a0)]);
        let mut a = super::Args::new(game);
        a.debug_menus = true;
        a.screen = Some("debugmodules".into());
        let mut gui = super::Gui::new(&a).expect("gui");
        let f = gui.front.as_ref().expect("the screen");
        let panel = f.panels()[0];
        let row0 = f.controls().iter().find(|c| c.0 == "ROW0").map(|c| c.2).expect("ROW0");
        assert_eq!(events(&mut gui, row0), [(0x2d, panel, 0x8c1930), (0x27, panel, 0x8c1930)]);
    }

    #[test]
    fn the_feats_chart_takes_the_mouse_as_expected() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut gui = super::Gui::new(&args(game, "newgame")).expect("gui");
        let path = "click=BTN_NEWGAME;click=BTN_SEL3;click=CUST_CHAR_BTN;click=BTN_STEPNAME1;click=BTN_ACCEPT;click=BTN_STEPNAME2;click=BTN_RECOMMENDED;click=BTN_ACCEPT;click=BTN_STEPNAME3;click=BTN_RECOMMENDED;click=BTN_ACCEPT;click=BTN_STEPNAME4;click=BTN_OK";
        for step in path.split(';') {
            gui.step(step).expect(step);
        }
        let picker = |gui: &mut super::Gui| {
            let p = gui.chargen().and_then(|c| c.feat_picker()).expect("the feats screen").clone();
            (p.selected, p.left, p.picks.clone(), p.chart.clone())
        };
        let front = |gui: &mut super::Gui| gui.chargen().and_then(|c| c.front());
        let texts = |gui: &mut super::Gui| -> String {
            let draws = gui.frame(0.0).expect("frame");
            draws
                .iter()
                .filter_map(|d| match d {
                    super::Draw::Text { string, .. } => Some(String::from_utf8_lossy(&string.text).into_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("|")
        };
        let said = |gui: &mut super::Gui| gui.chargen().map(|c| c.said.clone()).unwrap_or_default();
        let (first, left, picks, chart) = picker(&mut gui);
        assert_eq!((left, picks.len()), (1, 0));
        // Row 3 of the Guardian's chart: Caution (7, available) then Improved Caution (117, not yet available); row 2
        // starts with Armor Proficiency: Light (5, granted).
        assert_eq!((chart[2][0], chart[2][1], chart[1][0]), (7, 117, 5), "{chart:?}");
        let before = texts(&mut gui);
        // The mouse over a cell: nothing changes.
        gui.step("hover=FEAT:3,1").expect("hover");
        assert_eq!(picker(&mut gui).0, first);
        assert_eq!(texts(&mut gui), before);
        // A click selects and shows Caution, its description in LB_DESC; the pick is still left.
        gui.step("click=FEAT:3,1").expect("click");
        let (selected, left, picks, _) = picker(&mut gui);
        assert_eq!((selected, left, picks.len()), (7, 1, 0));
        let shown = texts(&mut gui);
        assert!(shown.contains("Caution") && shown.contains("Demolitions"), "{shown}");
        // A double click on it takes it: the pick is used.
        gui.step("doubleclick=FEAT:3,1").expect("take");
        let (selected, left, picks, _) = picker(&mut gui);
        assert_eq!((selected, left, picks.clone()), (7, 0, vec![7]));
        assert!(said(&mut gui).iter().any(|l| l.contains("0x1f9") && l.contains("taken or given back")));
        // Improved Caution cannot be taken: the game's refusal, a message box over the screen; nothing taken.
        gui.step("doubleclick=FEAT:3,2").expect("refused");
        assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::Message));
        assert!(said(&mut gui).iter().any(|l| l.starts_with("message 0xa4c8")), "{:?}", said(&mut gui));
        gui.step("click=BTN_OK").expect("ok");
        assert_eq!(picker(&mut gui).2, vec![7]);
        // A granted feat is refused with 0xa4c7.
        gui.step("doubleclick=FEAT:2,1").expect("granted");
        assert!(said(&mut gui).iter().any(|l| l.starts_with("message 0xa4c7")));
        gui.step("click=BTN_OK").expect("ok");
        // A double click on the picked feat gives it back.
        gui.step("doubleclick=FEAT:3,1").expect("give back");
        let (_, left, picks, _) = picker(&mut gui);
        assert_eq!((left, picks.len()), (1, 0));
        // A press between the cells of row 3 (on the first arrow) selects its first cell
        // a single click on an unselected cell never takes it.
        gui.step("click=FEAT:2,1").expect("away");
        let super::Kind::Chargen(c) = &gui.kind else { panic!("the new game") };
        let (x1, y1) = c.feat_cell_point(&mut gui.world, 2, 0).unwrap();
        let (x2, _) = c.feat_cell_point(&mut gui.world, 2, 1).unwrap();
        gui.mouse_move((x1 + x2) / 2, y1).expect("mouse");
        gui.click(true);
        gui.click(false);
        let (selected, left, _, _) = picker(&mut gui);
        assert_eq!((selected, left), (7, 1));
        // Taken again by the mouse, OK goes on; the name and Play write the character with it.
        gui.step("doubleclick=FEAT:3,1").expect("take");
        gui.step("click=BTN_ACCEPT").expect("accept");
        let c = gui.chargen().unwrap();
        assert_eq!((c.front(), c.step), (Some(super::gui_chargen::Kind::Custom), 4));
        assert!(c.character.as_ref().unwrap().stats.feats.contains(&7));
        for step in ["click=BTN_STEPNAME5", "click=END_BTN", "click=BTN_STEPNAME6"] {
            gui.step(step).expect(step);
        }
        // The character file Play wrote holds Caution in its FeatList.
        let bic = gui.chargen().and_then(|c| c.bic.clone()).expect("the character file");
        let gff = tsl_formats::gff::Gff::parse(&bic).expect("a GFF");
        let Some(tsl_formats::gff::Value::List(list)) = gff.root.get("FeatList") else { panic!("no FeatList") };
        assert!(list.iter().any(|s| s.get("Feat") == Some(&tsl_formats::gff::Value::Word(7))), "{list:?}");
    }

    /// The wheel over the feats chart scrolls it a row a notch and takes no feat (the manager's, which
    /// the game's wheel reaches on every screen: only calls it); a click then selects the cell that is
    /// under the mouse now, and the wheel back up brings the first row back.
    #[test]
    fn the_wheel_scrolls_the_feats_chart_and_a_click_hits_the_scrolled_row() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut gui = super::Gui::new(&args(game, "newgame")).expect("gui");
        let path = "click=BTN_NEWGAME;click=BTN_SEL3;click=CUST_CHAR_BTN;click=BTN_STEPNAME1;click=BTN_ACCEPT;click=BTN_STEPNAME2;click=BTN_RECOMMENDED;click=BTN_ACCEPT;click=BTN_STEPNAME3;click=BTN_RECOMMENDED;click=BTN_ACCEPT;click=BTN_STEPNAME4;click=BTN_OK";
        for step in path.split(';') {
            gui.step(step).expect(step);
        }
        let list = gui.controls_now().iter().find(|t| t.0 == "LB_FEATS").map(|t| t.2).expect("LB_FEATS");
        let before = gui.list_info(list).expect("the list");
        assert_eq!(before.0, 0, "{before:?}");
        gui.step("wheel=LB_FEATS:-3").expect("wheel down");
        let after = gui.list_info(list).expect("the list");
        assert_eq!((after.0, after.2), (3, before.2), "three notches down are three rows");
        let picker = |gui: &mut super::Gui| gui.chargen().and_then(|c| c.feat_picker()).expect("the feats screen").clone();
        let p = picker(&mut gui);
        assert_eq!((p.left, p.picks.len()), (1, 0), "the wheel takes nothing");
        gui.step("click=FEAT:5,1").expect("click");
        let p = picker(&mut gui);
        assert_eq!(p.selected, p.chart[4][0], "the fifth row's first cell, two rows down the scrolled list");
        assert_eq!((p.left, p.picks.len()), (1, 0));
        gui.step("wheel=LB_FEATS:+3").expect("wheel up");
        assert_eq!(gui.list_info(list).expect("the list").0, 0);
    }

    /// The new game up to the feats screen (the Guardian's custom path), the gained feats' pop-up closed.
    fn to_the_feats(game: std::path::PathBuf) -> super::Gui {
        let mut gui = super::Gui::new(&args(game, "newgame")).expect("gui");
        let path = "click=BTN_NEWGAME;click=BTN_SEL3;click=CUST_CHAR_BTN;click=BTN_STEPNAME1;click=BTN_ACCEPT;click=BTN_STEPNAME2;click=BTN_RECOMMENDED;click=BTN_ACCEPT;click=BTN_STEPNAME3;click=BTN_RECOMMENDED;click=BTN_ACCEPT;click=BTN_STEPNAME4;click=BTN_OK";
        for step in path.split(';') {
            gui.step(step).expect(step);
        }
        gui
    }

    /// The middle of `tag` on the front screen of the new game (its panel's place plus the control's), in GUI pixels.
    fn front_point(gui: &mut super::Gui, tag: &str) -> (i32, i32) {
        let super::Kind::Chargen(c) = &gui.kind else { panic!("the new game") };
        let s = c.screens.last().expect("a screen");
        let (panel, control) = (s.panel, s.get(tag).unwrap_or_else(|| panic!("no {tag} on the front screen")));
        let p = gui.world.rext(panel + tsl_gui::obj::panel::EXTENT).unwrap();
        let e = gui.world.rext(control + tsl_gui::obj::control::EXTENT).unwrap();
        (p.left + e.left + e.width / 2, p.top + e.top + e.height / 2)
    }

    /// The window's own left click at `tag` of the front screen: the cursor moved there (window_cursor), the button down
    /// and up (mouse_button), as winit's events reach them. What the release clicked.
    fn window_click(gui: &mut super::Gui, tag: &str) -> Option<String> {
        let (x, y) = front_point(gui, tag);
        let (w, h) = (gui.width, gui.height);
        gui.window_cursor(f64::from(x), f64::from(y), (w, h));
        assert_eq!(gui.hover().map(|h| h.1).as_deref(), Some(tag), "{tag} is under the mouse at ({x}, {y})");
        assert_eq!(gui.mouse_button(super::mouse::Button::Left, true), None);
        gui.mouse_button(super::mouse::Button::Left, false)
    }

    /// Report 9 of the play session: the refusal 0xa622 a second double click raises with no pick left closes by the
    /// window's mouse on its OK. The press on the chart had given LB_FEATS the left button's capture; the release went
    /// to the control under the mouse, not to the capture, so the capture stayed and the manager's
    /// HandleMouseMove gave every later move to the list: OK was never under the mouse. And Escape (0xdf, the manager's
    /// back 0x28: OK, the box has no Cancel) and Enter (0x27 to its active control, OK) close it too.
    #[test]
    fn the_feats_screens_refusal_closes_by_the_mouse_enter_and_escape() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut gui = to_the_feats(game);
        let front = |gui: &mut super::Gui| gui.chargen().and_then(|c| c.front());
        gui.step("doubleclick=FEAT:3,1").expect("take Caution");
        assert_eq!(gui.chargen().and_then(|c| c.feat_picker()).map(|p| p.left), Some(0));
        gui.step("doubleclick=FEAT:1,1").expect("a second feat");
        assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::Message));
        assert!(gui.chargen().unwrap().said.iter().any(|l| l.starts_with("message 0xa622")));
        assert_eq!(window_click(&mut gui, "BTN_OK").as_deref(), Some("BTN_OK"));
        assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::Feats), "OK closed the box");
        // The chart takes the mouse again after it: a click selects a cell.
        gui.step("click=FEAT:3,1").expect("click");
        assert_eq!(gui.chargen().and_then(|c| c.feat_picker()).map(|p| p.selected), Some(7));
        for key in [winit::keyboard::KeyCode::Escape, winit::keyboard::KeyCode::Enter] {
            gui.step("doubleclick=FEAT:1,1").expect("a second feat again");
            assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::Message), "{key:?}");
            gui.key(key).expect("key");
            assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::Feats), "{key:?} closed the box");
        }
        assert_eq!(gui.chargen().and_then(|c| c.feat_picker()).map(|p| p.picks.clone()), Some(vec![7]), "nothing else taken");
    }

    /// Report 10 of the play session: a box over the feats screen leaves the screen in view. The chart's cells
    /// (CSWGuiSkillFlow::Draw, drawn as the list's items) were drawn only while the feats screen was the front one
    /// now they are drawn whenever its panel is (DetermineNeedToDraw's bit), right after it, so the box covers them
    /// where it lies over them. The selected cell's frame pulses: its alpha is the
    /// GUI's pulse, the others' 1.
    #[test]
    fn a_box_over_the_feats_screen_leaves_the_chart_drawn_under_it() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut gui = to_the_feats(game);
        let cells = |draws: &[super::Draw]| draws.iter().filter(|d| matches!(d, super::Draw::Image { name, .. } if name == b"uibit_abi_back")).count();
        let before = cells(&gui.frame(1.0 / 30.0).expect("frame"));
        assert!(before > 10, "{before} cells");
        gui.step("doubleclick=FEAT:3,1").expect("take Caution");
        gui.step("doubleclick=FEAT:1,1").expect("a second feat");
        assert_eq!(gui.chargen().and_then(|c| c.front()), Some(super::gui_chargen::Kind::Message));
        let draws = gui.frame(1.0 / 30.0).expect("frame");
        assert_eq!(cells(&draws), before, "the chart is drawn under the box");
        let last_cell = draws.iter().rposition(|d| matches!(d, super::Draw::Image { name, .. } if name == b"uibit_abi_back")).unwrap();
        let message = draws
            .iter()
            .position(|d| matches!(d, super::Draw::Text { string, .. } if String::from_utf8_lossy(&string.text).contains("available feats")))
            .expect("the box's text");
        assert!(last_cell < message, "the cells ({last_cell}) are drawn before the box ({message}), not over it");
        // The selected cell pulses: some frames of the pulse are under 1, every other cell's frame is 1.
        let mut seen = Vec::new();
        for _ in 0..12 {
            let draws = gui.frame(0.1).expect("frame");
            let alphas: Vec<f32> = draws.iter().filter_map(|d| match d {
                super::Draw::Image { name, alpha, .. } if name == b"uibit_abi_back" => Some(*alpha),
                _ => None,
            }).collect();
            assert_eq!(alphas.iter().filter(|&&a| a != 1.0).count() <= 1, true, "{alphas:?}");
            seen.extend(alphas.into_iter().filter(|&a| a != 1.0));
        }
        assert!(seen.iter().any(|&a| a < 0.9), "the selected frame pulses: {seen:?}");
    }

    /// A confirmation with Cancel: Cancel by the
    /// window's mouse keeps the character, Escape is back (0x28) and answers Cancel too
    /// OK by the mouse runs the callback (the custom panel gives way to quick or custom).
    #[test]
    fn the_custom_panels_cancel_confirmation_answers_by_the_mouse_and_escape() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut gui = super::Gui::new(&args(game, "newgame")).expect("gui");
        for step in ["click=BTN_NEWGAME", "click=BTN_SEL3", "click=CUST_CHAR_BTN", "click=BTN_STEPNAME1", "click=BTN_ACCEPT"] {
            gui.step(step).expect(step);
        }
        let state = |gui: &mut super::Gui| gui.chargen().map(|c| (c.front(), c.step, c.mode)).unwrap();
        let custom = state(&mut gui);
        assert_eq!((custom.0, custom.2), (Some(super::gui_chargen::Kind::Custom), super::gui_chargen::Mode::Custom));
        assert!(custom.1 > 0);
        assert_eq!(window_click(&mut gui, "BTN_CANCEL").as_deref(), Some("BTN_CANCEL"));
        assert_eq!(gui.chargen().and_then(|c| c.front()), Some(super::gui_chargen::Kind::Message), "the confirmation is up");
        assert_eq!(window_click(&mut gui, "BTN_CANCEL").as_deref(), Some("BTN_CANCEL"), "the box's Cancel");
        assert_eq!(state(&mut gui), custom, "Cancel keeps the character");
        window_click(&mut gui, "BTN_CANCEL");
        gui.key(winit::keyboard::KeyCode::Escape).expect("escape");
        assert_eq!(state(&mut gui), custom, "Escape is back: Cancel");
        window_click(&mut gui, "BTN_CANCEL");
        assert_eq!(window_click(&mut gui, "BTN_OK").as_deref(), Some("BTN_OK"));
        let after = state(&mut gui);
        assert_eq!((after.1, after.2), (0, super::gui_chargen::Mode::QuickOrCustom), "OK cancelled the character");
    }

    /// The level up's powers step (the Exile of 201TEL to level 30, `--gui levelup`): the automatic powers' pop-up and the
    /// refusal 0x1eba5 (OK with a pick left) close by the window's mouse, the chart is drawn under them, and the chart
    /// takes the mouse as the feats chart does (the constructor AddEvent 0x1f8 and 0x1f9
    /// on LB_POWERS, SetSelectOnLeftClick 1): a click selects the cell under the mouse, a double click on the
    /// selected cell picks it. (The release on a row used to select by a third of the row's width, and nothing picked.)
    #[test]
    fn the_level_ups_powers_step_takes_the_mouse_and_its_boxes_close_by_it() {
        let Some(game) = tsl_render::steam_install() else { return };
        let save = std::path::PathBuf::from("__REDEMPTION_TEST_SAVES__/201TEL");
        if !save.is_dir() {
            return;
        }
        let mut a = args(game, "levelup");
        a.save = Some(save);
        let mut gui = super::Gui::new(&a).expect("gui");
        let front = |gui: &mut super::Gui| gui.chargen().and_then(|c| c.front());
        let cells = |draws: &[super::Draw]| draws.iter().filter(|d| matches!(d, super::Draw::Image { name, .. } if name == b"uibit_abi_back")).count();
        assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::SkillInfo), "the granted feats' pop-up");
        assert_eq!(window_click(&mut gui, "BTN_OK").as_deref(), Some("BTN_OK"));
        for step in ["click=BTN_STEPNAME2", "click=BTN_RECOMMENDED", "click=BTN_ACCEPT", "click=BTN_STEPNAME4"] {
            gui.step(step).expect(step);
        }
        assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::SkillInfo), "the automatic powers' pop-up");
        let under = cells(&gui.frame(1.0).expect("frame"));
        assert!(under > 10, "the chart under the pop-up: {under} cells");
        gui.frame(1.0).expect("a second, so the next press is no double click");
        assert_eq!(window_click(&mut gui, "BTN_OK").as_deref(), Some("BTN_OK"));
        assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::Powers));
        gui.frame(1.0).expect("frame");
        assert_eq!(window_click(&mut gui, "ACCEPT_BTN").as_deref(), Some("ACCEPT_BTN"));
        assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::Message), "0x1eba5: a power to pick");
        assert_eq!(cells(&gui.frame(1.0).expect("frame")), under, "the chart under the box");
        assert_eq!(window_click(&mut gui, "BTN_OK").as_deref(), Some("BTN_OK"));
        assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::Powers));
        let powers = |gui: &mut super::Gui| gui.chargen().and_then(|c| c.levelup.as_ref()).and_then(|l| l.powers.clone()).expect("the powers");
        let p = powers(&mut gui);
        let (row, col) = (1usize, 0usize);
        let id = p.chart[row][col];
        assert!(p.available.contains(&id), "{id} can be picked ({:?})", p.available);
        gui.frame(1.0).expect("frame");
        gui.step("click=FEAT:2,1").expect("click");
        let p = powers(&mut gui);
        assert_eq!((p.selected, p.picked.len()), (id, 0), "a click selects, picks nothing");
        gui.frame(1.0).expect("frame");
        gui.step("doubleclick=FEAT:2,1").expect("double click");
        let p = powers(&mut gui);
        assert_eq!((p.selected, p.picked.clone(), p.left), (id, vec![id], 0), "a double click on the selected cell picks it");
    }

    /// The manager's modal rule for a box over the feats screen (reviewer's check, report 9): a press on OK that ends
    /// outside the box clicks nothing (the box stays), a press on the chart under the box reaches no control (the
    /// manager gives the mouse to the modal panel alone) and a release on OK after it clicks nothing, the wheel over
    /// the chart under the box and over the box leaves the chart's picks alone, a second press right after OK's click (a
    /// double click on OK) lands on no control of the screen below, and the right button does nothing to the box.
    #[test]
    fn a_box_over_the_feats_screen_takes_the_mouse_alone() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut gui = to_the_feats(game);
        let front = |gui: &mut super::Gui| gui.chargen().and_then(|c| c.front());
        let picks = |gui: &mut super::Gui| gui.chargen().and_then(|c| c.feat_picker()).map(|p| (p.picks.clone(), p.selected, p.left));
        gui.step("doubleclick=FEAT:3,1").unwrap();
        gui.frame(1.0).unwrap();
        gui.step("doubleclick=FEAT:1,1").unwrap();
        assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::Message));
        gui.frame(1.0).unwrap();
        let base = picks(&mut gui);
        let (w, h) = (gui.width, gui.height);
        let (ox, oy) = front_point(&mut gui, "BTN_OK");
        let mv = |gui: &mut super::Gui, x: i32, y: i32| { gui.window_cursor(f64::from(x), f64::from(y), (w, h)); };
        // B: press on OK, release outside the box.
        mv(&mut gui, ox, oy);
        assert_eq!(gui.mouse_button(super::mouse::Button::Left, true), None);
        mv(&mut gui, 60, 60);
        let r = gui.mouse_button(super::mouse::Button::Left, false);
        assert_eq!(r, None, "B: released outside OK");
        assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::Message), "B: the box stays");
        gui.frame(1.0).unwrap();
        // C: press on the chart under the box, release on OK.
        let (cx, cy) = { let super::Kind::Chargen(c) = &gui.kind else { panic!() }; c.feat_cell_point(&mut gui.world, 4, 0).unwrap() };
        mv(&mut gui, cx, cy);
        assert_eq!(gui.hover(), None, "C: no control of the screen below is under the mouse");
        assert_eq!(gui.mouse_button(super::mouse::Button::Left, true), None);
        mv(&mut gui, ox, oy);
        let r = gui.mouse_button(super::mouse::Button::Left, false);
        assert_eq!(r, None, "C: a release on OK after a press elsewhere clicks nothing");
        assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::Message), "C: the box stays");
        assert_eq!(picks(&mut gui), base, "C: nothing changed");
        gui.frame(1.0).unwrap();
        // D: the wheel over the chart under the box and over the box.
        mv(&mut gui, cx, cy);
        gui.wheel(-120 * 3);
        mv(&mut gui, ox, oy);
        gui.wheel(-120 * 3);
        mv(&mut gui, cx, cy);
        gui.wheel(120 * 3);
        assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::Message));
        assert_eq!(picks(&mut gui), base);
        // A: a double click on OK.
        gui.frame(1.0).unwrap();
        mv(&mut gui, ox, oy);
        assert_eq!(gui.mouse_button(super::mouse::Button::Left, true), None);
        assert_eq!(gui.mouse_button(super::mouse::Button::Left, false).as_deref(), Some("BTN_OK"));
        assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::Feats));
        gui.mouse_button(super::mouse::Button::Left, true);
        gui.mouse_button(super::mouse::Button::Left, false);
        assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::Feats), "A: the second press of the double click did nothing");
        assert_eq!(picks(&mut gui), base);
        // F: right button on the box.
        gui.frame(1.0).unwrap();
        gui.step("doubleclick=FEAT:1,1").unwrap();
        assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::Message));
        gui.mouse_button(super::mouse::Button::Right, true);
        gui.mouse_button(super::mouse::Button::Right, false);
        assert_eq!(front(&mut gui), Some(super::gui_chargen::Kind::Message));
    }

    #[test]
    fn redeemed_arcade_logo_animates_yellow_to_red_gradient_and_stays_in_bounds() {
        let rect = [480, 560, 320, 30];
        let v0 = super::build_redeemed_arcade_logo_vertices(rect, 0.0);
        let v1 = super::build_redeemed_arcade_logo_vertices(rect, 0.45);
        assert!(!v0.is_empty(), "16-bit arcade logo must emit vertices");
        assert_eq!(v0.len() % 6, 0, "vertices must form complete quads");

        // Confirm vertical yellow top -> crimson red bottom colors are both present.
        let has_yellow = v0.iter().any(|v| v.color[0] > 0.9 && v.color[1] > 0.78 && v.color[2] < 0.5);
        let has_red = v0.iter().any(|v| v.color[0] > 0.5 && v.color[1] < 0.25 && v.color[2] < 0.15);
        assert!(has_yellow && has_red, "logo must span vertical arcade yellow-to-red fire gradient");

        // Confirm colors animate cleanly over time (palette wave + glint/star pulse).
        let changed = v0.iter().zip(v1.iter()).any(|(a, b)| a.color != b.color);
        assert!(changed, "16-bit arcade logo gradient/glint must animate between frames");

        // Confirm all vertices stay tightly centered around the tagline placement rect.
        for v in &v0 {
            assert!(v.pos[0] >= (rect[0] - 80) as f32 && v.pos[0] <= (rect[0] + rect[2] + 80) as f32);
            assert!(v.pos[1] >= (rect[1] - 24) as f32 && v.pos[1] <= (rect[1] + rect[3] + 24) as f32);
        }
    }

    #[test]
    fn chunked_tessellate_matches_full_tessellate_exactly() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut gui = super::Gui::new(&args(game, "hud")).expect("gui");
        let draws = gui.frame(1.0 / 60.0).expect("frame");
        let size = (gui.width.max(1), gui.height.max(1));
        let (ref_verts, ref_batches) = super::tessellate(&mut gui.world.host, &draws, size);
        let mut chunk_verts = Vec::new();
        let mut chunk_batches = Vec::new();
        let (parent_vps, chunks) = super::split_widget_chunks(&draws, size.0, size.1);
        assert!(chunks.len() > 5, "HUD should split into independent widget chunks (got {})", chunks.len());
        let mut world = tsl_gui::drawworld::DrawWorld::new(&mut gui.world.host, size.0 as i32, size.1 as i32).expect("draw world");
        for (parent_vp_idx, chunk) in chunks {
            let parent_vp = parent_vp_idx.map(|idx| &parent_vps[idx]);
            let (cv, cb) = super::tessellate_with_world(&mut world, parent_vp, chunk, size);
            super::append_tess_chunk(&mut chunk_verts, &mut chunk_batches, &cv, &cb);
        }
        assert_eq!(chunk_batches, ref_batches, "chunked batches must match full tessellate exactly");
        assert_eq!(chunk_verts.len(), ref_verts.len(), "chunked vertex count must match full tessellate exactly");
        for (i, (a, b)) in chunk_verts.iter().zip(&ref_verts).enumerate() {
            assert_eq!(a.pos, b.pos, "vertex {i} pos mismatch");
            assert_eq!(a.uv, b.uv, "vertex {i} uv mismatch");
            assert_eq!(a.color, b.color, "vertex {i} color mismatch");
        }
    }
}
