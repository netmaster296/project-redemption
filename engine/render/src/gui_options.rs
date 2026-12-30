use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{button, control, navigable, slider};
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};

use crate::client_options::{ClientOptions, feedback, fps_limit_label, game, step_fps_limit};
use crate::gui::ResHost;
use crate::gui_menu::{self, Act, Ctx, EV_BACK, Panel, Request, Rows, Screen, TextBox};
use tsl_render::options_setters::SetterCalls;
use crate::menu_data::Tables;

/// What the options screens read and change: the 2DAs, the log, the requests to the viewer and
/// CClientOptions. (The in-game menu's `Ctx` carries these and the simulation; the main menu's
/// options have no simulation, so the screens take only this.)
pub struct OCtx<'a> {
    pub tables: &'a mut Tables,
    pub log: &'a mut Vec<String>,
    pub requests: &'a mut Vec<Request>,
    pub options: &'a mut ClientOptions,
}

impl OCtx<'_> {
    /// Runs `f` on the options with the setters' calls recorded, and queues what it recorded as one
    /// `Request::Effects` (the engine is up: the GUI manager, the client app and the sound engine answer).
    pub fn fx<R>(&mut self, f: impl FnOnce(&mut ClientOptions, &mut crate::options_effects::Fx) -> R) -> R {
        let mut fx = crate::options_effects::Fx::up();
        let r = f(self.options, &mut fx);
        if !fx.effects.is_empty() {
            self.requests.push(Request::Effects(fx.effects));
        }
        r
    }
}

/// An options screen: `gui_menu::Screen` without the simulation.
pub trait OptScreen {
    fn panel(&self) -> &Panel;
    fn panels(&self) -> Vec<u32> {
        vec![self.panel().panel]
    }
    fn controls(&self) -> crate::gui::Controls {
        self.panel().controls.clone()
    }
    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()>;
    fn update(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut OCtx) -> Res<()> {
        Ok(())
    }
    fn input(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut OCtx, _event: u32) -> Res<Act> {
        Ok(Act::Pass)
    }
    fn clicked(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut OCtx, _c: u32) -> Res<Act> {
        Ok(Act::Done)
    }
    fn hovered(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut OCtx, _c: u32) -> Res<()> {
        Ok(())
    }
    /// The controls' event 1: the hover left `c` (gui_menu.rs `Screen::left`).
    fn left(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut OCtx, _c: u32) -> Res<()> {
        Ok(())
    }
    /// The screen under a closed one shows again (the Graphics screen refills after Advanced
    /// closes).
    fn resumed(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut OCtx) -> Res<()> {
        Ok(())
    }
    /// A key the screen captures itself (the key mapping screen waiting for a key), named as
    /// bindablekeys.2da's KeyName; true when taken.
    fn key(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut OCtx, _name: &str) -> Res<bool> {
        Ok(false)
    }
    /// A key typed into a text field of the screen (the Co-op screen's address and name); true
    /// when taken.
    fn text_key(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut OCtx, _key: winit::keyboard::KeyCode) -> Res<bool> {
        Ok(false)
    }
    /// The screen closes itself (the Co-op screen once the host's game has arrived).
    fn wants_close(&self) -> bool {
        false
    }
}

/// An options screen as the in-game menu's `Screen`.
pub struct Sub(pub Box<dyn OptScreen>);

impl Screen for Sub {
    fn panel(&self) -> &Panel {
        self.0.panel()
    }
    fn panels(&self) -> Vec<u32> {
        self.0.panels()
    }
    fn controls(&self) -> crate::gui::Controls {
        self.0.controls()
    }
    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.0.opened(w, &mut o(cx))
    }
    fn update(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.0.update(w, &mut o(cx))
    }
    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        self.0.input(w, &mut o(cx), event)
    }
    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        self.0.clicked(w, &mut o(cx), c)
    }
    fn hovered(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<()> {
        self.0.hovered(w, &mut o(cx), c)
    }
    fn left(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<()> {
        self.0.left(w, &mut o(cx), c)
    }
}

impl Sub {
    pub fn key(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, name: &str) -> Res<bool> {
        self.0.key(w, &mut o(cx), name)
    }
}

fn o<'a>(cx: &'a mut Ctx) -> OCtx<'a> {
    OCtx { tables: cx.tables, log: cx.log, requests: cx.requests, options: cx.options }
}

/// The screen a button opens, built as its constructor builds it.
pub fn make(w: &mut MemWorld<ResHost>, kind: Kind, in_game: bool) -> Res<Box<dyn OptScreen>> {
    Ok(match kind {
        Kind::Main => Box::new(crate::gui_optscreens::OptionsMain::new(w)?),
        Kind::Resolution => Box::new(crate::gui_optscreens::Resolution::new(w)?),
        Kind::GraphicsAdvanced => Box::new(crate::gui_optscreens::GraphicsAdvanced::new(w)?),
        Kind::SoundAdvanced => Box::new(crate::gui_optscreens::SoundAdvanced::new(w)?),
        Kind::KeyMap => Box::new(crate::gui_keymap::KeyMap::new(w)?),
        Kind::Mods => Box::new(crate::gui_optscreens::OptionsMods::new(w)?),
        Kind::CoopBrowser => Box::new(crate::coop_menu::ServerBrowserScreen::new(w)?),
        Kind::CoopLobby => Box::new(crate::coop_menu::LobbySettingsScreen::new(w)?),
        k => Box::new(OptionsScreen::new(w, k, in_game)?),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// CSWGuiOptionsMain: the main menu's options.
    Main,
    Resolution,
    GraphicsAdvanced,
    SoundAdvanced,
    KeyMap,
    Gameplay,
    Feedback,
    Autopause,
    Graphics,
    Sound,
    Mouse,
    /// Project Redemption Mods screen (built on optautopause_p's circle-with-X checkboxes).
    Mods,
    /// Co-op Server Browser screen (LAN + online directory).
    CoopBrowser,
    /// Co-op Lobby Settings screen (name, password, hotjoin, UPnP, directory).
    CoopLobby,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Gameplay => "gameplay",
            Kind::Feedback => "feedback",
            Kind::Autopause => "autopause",
            Kind::Graphics => "graphics",
            Kind::Sound => "sound",
            Kind::Mouse => "mouse",
            Kind::Main => "main",
            Kind::Resolution => "resolution",
            Kind::GraphicsAdvanced => "advanced graphics",
            Kind::SoundAdvanced => "advanced sound",
            Kind::KeyMap => "key mapping",
            Kind::Mods => "mods",
            Kind::CoopBrowser => "co-op server browser",
            Kind::CoopLobby => "co-op lobby settings",
        }
    }

    fn gui(self) -> &'static str {
        match self {
            Kind::Gameplay => "optgameplay_p",
            Kind::Feedback => "optfeedback_p",
            Kind::Autopause => "optautopause_p",
            Kind::Graphics => "optgraphics_p",
            Kind::Sound => "optsound_p",
            Kind::Mouse => "optmouse_p",
            Kind::Main | Kind::Resolution | Kind::GraphicsAdvanced | Kind::SoundAdvanced | Kind::KeyMap | Kind::Mods | Kind::CoopBrowser | Kind::CoopLobby => "",
        }
    }

    /// The constructor's loads, in its order (a tag the .gui lacks is skipped by `build`).
    fn loads(self) -> &'static [&'static str] {
        match self {
            Kind::Gameplay => &[
                "BTN_DIFFICULTY", "CB_LEVELUP", "CB_AUTOSAVE", "CB_REVERSE", "CB_REVERSE_INGAME", "CB_DISABLEMOVE", "LBL_TITLE", "LB_DESC", "CB_INVERTCAM", "BTN_DIFFRIGHT", "BTN_DIFFLEFT", "BTN_BACK",
                "BTN_DEFAULT", "BTN_KEYMAP", "BTN_MOUSE", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3", "LBL_BAR4",
            ],
            Kind::Feedback => &["LB_OPTIONS", "LBL_TITLE", "LB_DESC", "BTN_BACK", "BTN_DEFAULT", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3"],
            Kind::Autopause => &[
                "CB_ENDROUND", "CB_ENEMYSIGHTED", "CB_MINESIGHTED", "CB_PARTYKILLED", "CB_ACTIONMENU", "CB_TRIGGERS", "LBL_TITLE", "LB_DETAILS", "BTN_DEFAULT", "BTN_BACK", "LBL_BAR1", "LBL_BAR2",
                "LBL_BAR3", "LBL_BAR4",
            ],
            // loads the Resolution button's arrows and CB_FORCESPEED too (optgraphics_p.gui has none of them).
            Kind::Graphics => &[
                "SLI_GAMMA", "LBL_TITLE", "LB_DESC", "LBL_GAMMA", "BTN_RESOLUTION", "BTN_RESOLUTIONLEFT", "BTN_RESOLUTIONRIGHT", "CB_SHADOWS", "CB_GRASS", "CB_FORCESPEED", "BTN_ADVANCED", "BTN_BACK",
                "BTN_DEFAULT", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3", "LBL_BAR4",
            ],
            // never loads optsound_p.gui's BTN_ADVANCED (it constructs the button and gives it, the
            // Advanced Sound screen, but the layout's button is not on the screen): the game's Sound screen has no
            // Advanced button (options_lifted::sound).
            Kind::Sound => &["SLI_MUSIC", "SLI_VO", "SLI_FX", "SLI_MOVIE", "LBL_MUSIC", "LBL_VO", "LBL_FX", "LBL_MOVIE", "LBL_TITLE", "LB_DESC", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3", "LBL_BAR4", "BTN_BACK", "BTN_DEFAULT"],
            Kind::Mouse => &["SLI_MOUSESEN", "LBL_MOUSESEN", "CB_REVBUTTONS", "LBL_TITLE", "LB_DESC", "BTN_BACK", "BTN_DEFAULT", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3", "LBL_BAR4"],
            _ => &[],
        }
    }

    /// The buttons the constructor clears the highlight bit of ( bit 2: the hover does not take the panel's active
    /// control to them), matching `options_lifted`'s constructors and `CSWGuiInGameGameplay` (
    /// `reference logic`).
    pub fn no_highlight(self) -> &'static [&'static str] {
        match self {
            Kind::Gameplay => &["BTN_DIFFLEFT", "BTN_DIFFRIGHT", "BTN_KEYMAP", "BTN_MOUSE", "BTN_BACK", "BTN_DEFAULT"],
            Kind::Feedback => &["BTN_DEFAULT", "BTN_BACK"],
            Kind::Graphics => &["BTN_RESOLUTION", "CB_SHADOWS", "CB_GRASS", "CB_FORCESPEED", "BTN_BACK", "BTN_DEFAULT", "BTN_ADVANCED"],
            Kind::Sound | Kind::Mouse => &["BTN_BACK", "BTN_DEFAULT"],
            _ => &[],
        }
    }

    /// The description box's tag.
    fn desc_tag(self) -> &'static str {
        if self == Kind::Autopause { "LB_DETAILS" } else { "LB_DESC" }
    }

    /// The strrefs the constructor stores in the controls'.
    fn customs(self) -> &'static [(&'static str, u32)] {
        match self {
            Kind::Gameplay => &[
                ("CB_LEVELUP", 0xa51a),
                ("CB_INVERTCAM", 0xbe39),
                ("CB_AUTOSAVE", 0x9496),
                ("CB_REVERSE", 0xbe3b),
                ("CB_REVERSE_INGAME", 0x19ffa),
                ("CB_DISABLEMOVE", 0xa5f4),
                ("BTN_MOUSE", 0xbe50),
                ("BTN_KEYMAP", 0xbe53),
            ],
            Kind::Feedback => &[],
            Kind::Autopause => &[("CB_ENDROUND", 0xa5cd), ("CB_ENEMYSIGHTED", 0xa5ce), ("CB_MINESIGHTED", 0xbe40), ("CB_PARTYKILLED", 0xa5cf), ("CB_ACTIONMENU", 0xbe41), ("CB_TRIGGERS", 0xbe42)],
            // CB_FORCESPEED's -100.
            Kind::Graphics => &[
                ("SLI_GAMMA", 0xa546),
                ("LBL_GAMMA", 0xa546),
                ("BTN_RESOLUTION", 0xbe43),
                ("BTN_RESOLUTIONLEFT", 0xbe43),
                ("BTN_RESOLUTIONRIGHT", 0xbe43),
                ("CB_SHADOWS", 0xbe44),
                ("CB_GRASS", 0xbe45),
                ("CB_FORCESPEED", 0xffff_ff9c),
                ("BTN_ADVANCED", 0xbe46),
            ],
            Kind::Sound => &[("SLI_MUSIC", 0xa547), ("SLI_VO", 0xa548), ("SLI_FX", 0xa549), ("SLI_MOVIE", 0xbb31)],
            Kind::Mouse => &[("SLI_MOUSESEN", 0xbe51), ("LBL_MOUSESEN", 0xbe51), ("CB_REVBUTTONS", 0xbe52)],
            _ => &[],
        }
    }

    /// The check boxes, in the constructor's order, with the option each one is.
    fn toggles(self) -> &'static [(&'static str, Field)] {
        match self {
            Kind::Gameplay => &[
                ("CB_LEVELUP", Field::Game(game::AUTO_LEVEL_UP)),
                ("CB_INVERTCAM", Field::Game(game::MOUSE_LOOK)),
                ("CB_AUTOSAVE", Field::Game(game::AUTOSAVE)),
                ("CB_REVERSE", Field::Game(game::REVERSE_MINIGAME_Y)),
                ("CB_REVERSE_INGAME", Field::Game(game::REVERSE_INGAME_Y)),
                ("CB_DISABLEMOVE", Field::Game(game::COMBAT_MOVEMENT)),
            ],
            Kind::Autopause => &[
                ("CB_ENDROUND", Field::Feedback(feedback::END_OF_COMBAT_ROUND)),
                ("CB_ENEMYSIGHTED", Field::Feedback(feedback::ENEMY_SIGHTED)),
                ("CB_MINESIGHTED", Field::Feedback(feedback::MINE_SIGHTED)),
                ("CB_PARTYKILLED", Field::Feedback(feedback::PARTY_KILLED)),
                ("CB_ACTIONMENU", Field::Feedback(feedback::ACTION_MENU)),
                ("CB_TRIGGERS", Field::Feedback(feedback::NEW_TARGET_SELECTED)),
            ],
            Kind::Graphics => &[("CB_SHADOWS", Field::Shadows), ("CB_GRASS", Field::Grass), ("CB_FORCESPEED", Field::ForceSpeed)],
            Kind::Mouse => &[("CB_REVBUTTONS", Field::ReverseButtons)],
            _ => &[],
        }
    }

    /// The sliders and the option each is (the sound screen's four, the gamma, the mouse's).
    fn sliders(self) -> &'static [(&'static str, Slide)] {
        match self {
            Kind::Graphics => &[("SLI_GAMMA", Slide::Gamma)],
            Kind::Sound => &[("SLI_MUSIC", Slide::Music), ("SLI_VO", Slide::Voice), ("SLI_FX", Slide::Effects), ("SLI_MOVIE", Slide::Movie)],
            Kind::Mouse => &[("SLI_MOUSESEN", Slide::MouseSensitivity)],
            _ => &[],
        }
    }
}

/// The feedback list's items: the bit of CClientOptions, the label's and the description's
/// strrefs.
pub const FEEDBACK_ITEMS: [(u32, u32, u32); 8] = [
    (feedback::HIDE_UNEQUIPPABLE, 0xa527, 0xa52e),
    (feedback::TUTORIAL_POPUPS, 0xa528, 0xa52f),
    (feedback::SUBTITLES, 0xa529, 0xa530),
    (feedback::MINI_MAP, 0xa52b, 0xa531),
    (feedback::FLOATING_NUMBERS, 0xa52d, 0xa533),
    (feedback::STATUS_SUMMARY, 0xa5d2, 0xa5d3),
    (feedback::HIDE_INGAME_GUI, 0xbe35, 0xbe3c),
    (feedback::TOOLTIPS, 0xbe38, 0xbe3f),
];

/// Non-TLK description sentinel and literal strings for the 9th Feedback toggle ("Wait on Load Screen").
const WAIT_ON_LOAD_DESC: u32 = 0xFFFF_FE01;
const WAIT_ON_LOAD_LABEL: &[u8] = b"Wait on Load Screen";
const WAIT_ON_LOAD_TEXT: &[u8] = b"When enabled, loading screens pause once loading finishes and wait for you to press A, Space, Enter, or Click to continue so you can view the area artwork and hints before cutscenes begin.";

/// Non-TLK description sentinel and literal text for the Graphics "FPS Limit" cycle button.
const FPS_LIMIT_DESC: u32 = 0xFFFF_FE02;
const FPS_LIMIT_TEXT: &[u8] = b"Sets the maximum frame rate (30, 60, 120, 144, or Unlimited). Choose Unlimited or 120/144 for unlocked high-refresh gameplay with low input latency, or 60/30 to cap GPU load and power draw. Takes effect immediately.";

#[derive(Clone, Copy, Debug)]
enum Field {
    Game(u32),
    Feedback(u32),
    Shadows,
    Grass,
    ReverseButtons,
    /// The hidden check box the Graphics constructor loads (CB_FORCESPEED; optgraphics_p.gui has none).
    ForceSpeed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slide {
    Gamma,
    Music,
    Voice,
    Effects,
    Movie,
    MouseSensitivity,
}

impl Field {
    fn get(self, o: &ClientOptions) -> bool {
        match self {
            Field::Game(b) => o.game_bit(b),
            Field::Feedback(b) => o.feedback_bit(b),
            Field::Shadows => o.shadows & 1 != 0,
            Field::Grass => o.grass & 1 != 0,
            Field::ReverseButtons => o.reverse_buttons & 1 != 0,
            Field::ForceSpeed => o.force_speed,
        }
    }

    fn flip(self, cx: &mut OCtx) {
        match self {
            Field::Game(b) if b == game::AUTO_LEVEL_UP => {
                cx.fx(|o, fx| o.cb_levelup(1, fx));
            }
            Field::Game(b) => cx.options.set_game_bit(b, !cx.options.game_bit(b)),
            Field::Feedback(b) => cx.options.set_feedback_bit(b, !cx.options.feedback_bit(b)),
            Field::Shadows => cx.fx(|o, fx| {
                o.set_shadows(u32::from(o.shadows == 0), fx);
                if o.shadows == 0 {
                    o.set_soft_shadows(0, fx);
                }
            }),
            Field::Grass => cx.fx(|o, fx| o.set_grass(u32::from(o.grass == 0), fx)),
            Field::ReverseButtons => cx.options.reverse_buttons = u32::from(cx.options.reverse_buttons == 0),
            Field::ForceSpeed => cx.fx(|o, fx| {
                // : ForceSpeed flipped; off clears the two flags, on sets the
                // frame buffer.
                o.force_speed = !o.force_speed;
                if o.force_speed {
                    o.set_frame_buffer(1, fx);
                } else {
                    fx.effects.push(crate::options_effects::Effect::ForceSpeedOff);
                }
            }),
        }
    }
}

impl Slide {
    fn get(self, o: &ClientOptions) -> i32 {
        i32::from(match self {
            Slide::Gamma => o.brightness,
            Slide::Music => o.music,
            Slide::Voice => o.voice,
            Slide::Effects => o.effects,
            Slide::Movie => o.movie,
            Slide::MouseSensitivity => o.mouse_sensitivity,
        })
    }

    fn set(self, cx: &mut OCtx, v: i32, max: i32) {
        let b = v as u8;
        // : the volume is cur / max (a float) for the sound engine, then the byte is stored.
        let volume = (v as f32 / max as f32) * 1.0 + 0.0;
        match self {
            Slide::Gamma => cx.options.brightness = b,
            Slide::Music => {
                cx.fx(|_, fx| fx.music_volume(volume));
                cx.options.music = b;
            }
            Slide::Voice => {
                cx.fx(|_, fx| fx.voice_volume(volume));
                cx.options.voice = b;
            }
            Slide::Effects => {
                cx.fx(|_, fx| fx.effects_volume(volume));
                cx.options.effects = b;
            }
            Slide::Movie => cx.options.movie = b,
            Slide::MouseSensitivity => cx.options.mouse_sensitivity = b,
        }
    }
}

pub struct OptionsScreen {
    pub kind: Kind,
    p: Panel,
    desc: TextBox,
    /// The feedback list's items.
    rows: Option<Rows>,
    /// The slider values last read (a change is the slider's 0x27 event).
    seen: Vec<i32>,
    /// The feedback item last described.
    last_item: u32,
    /// What the screen did, for the log.
    pub said: Vec<String>,
    /// The constructor's second argument: 1 from the in-game options screen (008a1df0), 0 from
    /// the main menu's. The Graphics screen's Resolution button opens the
    /// Resolution screen when it is 0 and a message box when it is 1.
    in_game: bool,
    /// The Graphics panel's : a restart of the renderer is due when it closes.
    reinit: bool,
    difficulty_hovered: bool,
}

/// The text parameters' flags word of a button (bit 6: drawn highlighted).
const TEXT_FLAGS: u32 = 0x38;

/// The difficulty button's text state on the hover and off it
pub fn difficulty_hover_colour(on: bool) -> ([f32; 3], u32) {
    if on { (tsl_render::gui_colours::HIGHLIGHT, 0x40) } else { (tsl_render::gui_colours::NORMAL, 0) }
}

fn set_difficulty_hover(w: &mut MemWorld<ResHost>, p: &Panel, on: bool) -> Res<()> {
    let Some(b) = p.get("BTN_DIFFICULTY") else { return Ok(()) };
    let params = gui_menu::text_params(Class::Button, b);
    let (colour, bit) = difficulty_hover_colour(on);
    gui_menu::set_color_at(w, params, colour)?;
    w.wbits(params + TEXT_FLAGS, 0x40, bit)
}

/// The slider's flags word (bit 0: highlighted).
pub const SLIDER_HIGHLIGHT: u32 = 0x1bc;

/// : the pad button's glyph before the button's
/// text.
pub fn hint(w: &mut MemWorld<ResHost>, p: &Panel, tag: &str, key: u8) -> Res<()> {
    let Some(c) = p.get(tag) else { return Ok(()) };
    let params = gui_menu::text_params(Class::Button, c);
    let now = w.exo_get(params)?;
    gui_menu::set_text_at(w, params, &tsl_items::create::hinted(key, &now))
}

/// A control's loses bit 2 (control::HIGHLIGHTS: the hover no longer moves the panel's active control to it), as the
/// options constructors do before their buttons' AddEvent.
pub fn clear_highlight(w: &mut MemWorld<ResHost>, p: &Panel, tags: &[&str]) -> Res<()> {
    for tag in tags {
        if let Some(c) = p.get(tag) {
            w.wbits(c + control::FLAGS, control::HIGHLIGHTS, 0)?;
        }
    }
    Ok(())
}

fn changed(cx: &mut OCtx) {
    cx.requests.push(Request::Options(Box::new(cx.options.clone())));
}

impl OptionsScreen {
    /// The constructor: the loads, the strrefs, the fill from the options.
    pub fn new(w: &mut MemWorld<ResHost>, kind: Kind, in_game: bool) -> Res<OptionsScreen> {
        let loads: Vec<(&str, u32)> = kind.loads().iter().map(|t| (*t, 1)).collect();
        let mut p = crate::gui_optcheck::build(w, kind.gui(), &loads)?;
        // on BTN_DEFAULT, right after the layout (every screen but the main one).
        if let Some(c) = p.get("BTN_DEFAULT") {
            crate::gui_optcheck::fit_default(w, c)?;
        }
        let list = p.get(kind.desc_tag()).unwrap_or(0);
        let desc = match kind {
            // : LB_DESC's sound index 1, and the item like its PROTOITEM, its height times the GUI
            // scale; : LB_DETAILS' item like its PROTOITEM as it is.
            Kind::Gameplay => {
                if list != 0 {
                    w.w8(list + tsl_gui::obj::listbox::SOUND, 1)?;
                }
                let mw = w.r16(w.manager + tsl_gui::obj::manager::WIDTH)? as i16;
                TextBox::like_proto(w, list, Some(tsl_render::gui_areatrans::scale(i32::from(mw))))?
            }
            Kind::Autopause => TextBox::like_proto(w, list, None)?,
            _ => TextBox::new(w, list)?,
        };
        // Every one of the six constructors puts the pad's glyphs before BTN_BACK's ('b') and BTN_DEFAULT's ('y') texts
        if matches!(kind, Kind::Gameplay | Kind::Autopause | Kind::Feedback | Kind::Graphics | Kind::Sound | Kind::Mouse) {
            hint(w, &p, "BTN_BACK", 0x62)?;
            hint(w, &p, "BTN_DEFAULT", 0x79)?;
        }
        clear_highlight(w, &p, kind.no_highlight())?;
        for &(tag, strref) in kind.customs() {
            if let Some(c) = p.get(tag) {
                w.w32(c + control::CUSTOM, strref)?;
            }
        }
        if kind == Kind::Graphics
            && let Some(c) = p.get("CB_FORCESPEED")
        {
            let data = w.host.res.read("custom", "txt").ok().flatten();
            let text = tsl_render::gamepad_text::Strings::load(data.as_deref(), tsl_render::gamepad_text::CUSTOM_STRIDE).text("english", 0).to_vec();
            gui_menu::set_text_at(w, gui_menu::text_params(Class::Toggle, c), &text)?;
        }
        if kind == Kind::Graphics && in_game {
            if let Some(c) = p.get("BTN_RESOLUTION") {
                for border in [button::BORDER, button::HILIGHT] {
                    for (i, v) in tsl_render::gui_colours::GREY.into_iter().enumerate() {
                        w.wf32(c + border + tsl_gui::obj::border::COLOR + 4 * i as u32, v)?;
                    }
                }
                gui_menu::set_default_color_at(w, gui_menu::text_params(Class::Button, c), tsl_render::gui_colours::DARK)?;
            }
        }
        // Add a native-styled "FPS Limit" cycle button inside LBL_BAR4 directly below CB_FORCESPEED
        // (falling back to CB_GRASS if CB_FORCESPEED is absent), with zero overlap against every
        // sibling control at every resolution.
        if kind == Kind::Graphics
            && let (Some(anchor), Some(btn_res), Some(btn_adv)) = (
                p.get("CB_FORCESPEED").or_else(|| p.get("CB_GRASS")),
                p.get("BTN_RESOLUTION"),
                p.get("BTN_ADVANCED"),
            )
        {
            let anchor_ext = gui_menu::extent_of(w, anchor + control::EXTENT)?;
            let adv_ext = gui_menu::extent_of(w, btn_adv + control::EXTENT)?;
            let pad = (adv_ext[3] / 2).max(8);
            let fps_ext = [anchor_ext[0], anchor_ext[1] + anchor_ext[3] + pad, anchor_ext[2], adv_ext[3]];
            let btn_fps = w.new_control(Class::Button)?;
            let ext_at = gui_menu::put_extent(w, fps_ext)?;
            w.vcall(btn_fps, gui_menu::V_INITIALIZE_LIKE, &[ext_at, btn_adv, 1f32.to_bits()])?;
            gui_menu::set_text_at(w, gui_menu::text_params(Class::Button, btn_fps), b"FPS Limit: Unlimited")?;
            w.w32(btn_fps + control::CUSTOM, FPS_LIMIT_DESC)?;
            w.tcall(gui_menu::F_BORDER_SET_PULSING, btn_fps + button::HILIGHT + tsl_gui::obj::border::PARAMS, &[1, 1, 0])?;
            w.tcall(gui_menu::F_PANEL_ADD_CONTROL, p.panel, &[btn_fps])?;
            // Wire vertical navigation between CB_FORCESPEED (or CB_GRASS) <-> BTN_FPSLIMIT <-> BTN_RESOLUTION.
            w.w32(anchor + navigable::DOWN, btn_fps)?;
            w.w32(btn_fps + navigable::UP, anchor)?;
            w.w32(btn_fps + navigable::DOWN, btn_res)?;
            w.w32(btn_fps + navigable::LEFT, 0)?;
            w.w32(btn_fps + navigable::RIGHT, 0)?;
            w.w32(btn_res + navigable::UP, btn_fps)?;
            w.reset_scratch();
            p.controls.push(("BTN_FPSLIMIT".to_string(), Class::Button, btn_fps));
        }
        // gives the eight list items the options check box's class.
        let rows = if kind == Kind::Feedback { Some(Rows::new(w, p.get("LB_OPTIONS").unwrap_or(0), Class::Toggle, 0).with_vtable(crate::gui_optcheck::vtable(w)?)) } else { None };
        let first = match kind {
            Kind::Gameplay => "BTN_DIFFICULTY",
            Kind::Feedback => "LB_OPTIONS",
            Kind::Autopause => "CB_ENDROUND",
            Kind::Graphics => "SLI_GAMMA",
            Kind::Sound => "SLI_MUSIC",
            Kind::Mouse => "SLI_MOUSESEN",
            _ => "",
        };
        if let Some(c) = p.get(first) {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, p.panel, &[c, 0])?;
            w.reset_scratch();
        }
        let n = kind.sliders().len();
        Ok(OptionsScreen { kind, p, desc, rows, seen: vec![i32::MIN; n], last_item: 0, said: Vec::new(), in_game, reinit: false, difficulty_hovered: false })
    }

    fn describe(&mut self, w: &mut MemWorld<ResHost>, strref: u32) -> Res<()> {
        if strref == WAIT_ON_LOAD_DESC {
            return self.desc.set(w, WAIT_ON_LOAD_TEXT);
        }
        if strref == FPS_LIMIT_DESC {
            return self.desc.set(w, FPS_LIMIT_TEXT);
        }
        let text = w.host.talk(strref);
        self.desc.set(w, &text)
    }

    /// The feedback item a click or key on `c` is for: the item itself, or the list's selected item
    /// (the mouse on the list selects the entry under it before the event).
    fn item_of(&self, w: &mut MemWorld<ResHost>, c: u32) -> Res<Option<u32>> {
        let Some(rows) = &self.rows else { return Ok(None) };
        if rows.rows.contains(&c) {
            return Ok(Some(c));
        }
        if c == rows.list {
            return Ok(gui_menu::selected(w, c)?.and_then(|s| rows.rows.get(s.0).copied()));
        }
        Ok(None)
    }

    /// The feedback item the mouse is on, when the hover is the list: the list's mouse position in
    /// its item area (HitCheckMouseLocal) against the items' extents.
    fn item_under_mouse(&self, w: &mut MemWorld<ResHost>, c: u32) -> Res<Option<u32>> {
        let Some(rows) = &self.rows else { return Ok(None) };
        if rows.rows.contains(&c) {
            return Ok(Some(c));
        }
        if c != rows.list {
            return Ok(None);
        }
        let y = w.ri32(c + tsl_gui::obj::listbox::LOCAL_Y)?;
        for &r in &rows.rows {
            let (top, height) = (w.ri32(r + control::EXTENT + 4)?, w.ri32(r + control::EXTENT + 12)?);
            if y >= top && y < top + height {
                return Ok(Some(r));
            }
        }
        Ok(None)
    }

    fn set_toggle(w: &mut MemWorld<ResHost>, c: u32, on: bool) -> Res<()> {
        w.wbits(c + button::TOGGLE_FLAGS, 1, u32::from(on))
    }

    pub fn fill(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        for &(tag, field) in self.kind.toggles() {
            if let Some(c) = self.p.get(tag) {
                Self::set_toggle(w, c, field.get(cx.options))?;
            }
        }
        if self.kind == Kind::Graphics && cx.options.soft_shadows != 0 {
            cx.fx(|o, fx| o.set_shadows(1, fx));
            if let Some(c) = self.p.get("CB_SHADOWS") {
                Self::set_toggle(w, c, true)?;
            }
        }
        for (i, &(tag, slide)) in self.kind.sliders().iter().enumerate() {
            if let Some(c) = self.p.get(tag) {
                let v = slide.get(cx.options);
                w.tcall(gui_menu::F_SLIDER_SET_CUR, c, &[v as u32])?;
                w.reset_scratch();
                // What the handler then does with the slider's value.
                self.seen[i] = w.ri32(c + slider::CUR)?;
            }
        }
        if self.kind == Kind::Gameplay {
            self.show_difficulty(w, cx)?;
        }
        if self.kind == Kind::Graphics {
            self.show_fps_limit(w, cx)?;
        }
        if self.kind == Kind::Feedback {
            self.fill_list(w, cx)?;
        }
        Ok(())
    }

    /// items and SetUpOptions: the eight vanilla feedback check boxes plus the
    /// "Wait on Load Screen" setting (ITEM8).
    fn fill_list(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        let mut texts: Vec<Vec<u8>> = FEEDBACK_ITEMS.iter().map(|i| w.host.talk(i.1)).collect();
        texts.push(WAIT_ON_LOAD_LABEL.to_vec());
        let Some(rows) = self.rows.as_mut() else { return Ok(()) };
        rows.set(w, &texts)?;
        let list: Vec<u32> = rows.rows.clone();
        for (i, &c) in list.iter().enumerate() {
            if let Some(item) = FEEDBACK_ITEMS.get(i) {
                w.w32(c + control::CUSTOM, item.2)?;
                Self::set_toggle(w, c, cx.options.feedback_bit(item.0))?;
            } else {
                w.w32(c + control::CUSTOM, WAIT_ON_LOAD_DESC)?;
                Self::set_toggle(w, c, cx.options.wait_on_load_screen)?;
            }
        }
        Ok(())
    }

    /// : the difficulty's name on the button, the arrows hidden at the ends.
    fn show_difficulty(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        let idx = i32::from(cx.options.difficulty);
        if let Some(strref) = cx.tables.int(&w.host, "difficultyopt", idx, "NAME") {
            gui_menu::set_strref(w, &self.p, "BTN_DIFFICULTY", strref as u32)?;
        }
        let rows = cx.tables.get(&w.host, "difficultyopt").map_or(0, |t| t.rows());
        gui_menu::set_visible(w, &self.p, "BTN_DIFFLEFT", idx != 0)?;
        gui_menu::set_visible(w, &self.p, "BTN_DIFFRIGHT", idx != rows - 2)?;
        Ok(())
    }

    fn step_difficulty(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, up: bool) -> Res<()> {
        let rows = cx.tables.get(&w.host, "difficultyopt").map_or(0, |t| t.rows());
        let idx = i32::from(cx.options.difficulty);
        let next = if up && idx != rows - 2 {
            idx + 1
        } else if !up && idx > 0 {
            idx - 1
        } else {
            return Ok(());
        };
        cx.options.difficulty = next as u8;
        self.show_difficulty(w, cx)?;
        self.said.push(format!("difficulty {next}"));
        changed(cx);
        Ok(())
    }

    fn show_fps_limit(&self, w: &mut MemWorld<ResHost>, cx: &OCtx) -> Res<()> {
        if let Some(c) = self.p.get("BTN_FPSLIMIT") {
            let label = format!("FPS Limit: {}", fps_limit_label(cx.options.fps_limit));
            gui_menu::set_text_at(w, gui_menu::text_params(Class::Button, c), label.as_bytes())?;
        }
        Ok(())
    }

    fn step_fps_limit_option(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, forward: bool) -> Res<()> {
        let next = step_fps_limit(cx.options.fps_limit, forward);
        cx.options.fps_limit = next;
        self.show_fps_limit(w, cx)?;
        self.said.push(format!("fps limit {}", fps_limit_label(next)));
        cx.requests.push(Request::WriteKey {
            section: crate::client_options::REDEMPTION.into(),
            key: "FpsLimit".into(),
            value: next.to_string(),
        });
        changed(cx);
        cx.requests.push(Request::Reinit);
        Ok(())
    }

    /// The section's Default button.
    fn defaults(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        let prev_fps = cx.options.fps_limit;
        match self.kind {
            Kind::Gameplay => cx.options.default_gameplay(),
            Kind::Feedback => cx.fx(|o, fx| o.default_feedback_with(fx)),
            Kind::Autopause => cx.options.default_autopause(),
            Kind::Graphics => cx.options.default_graphics(),
            Kind::Sound => cx.options.default_sound(),
            Kind::Mouse => cx.options.default_mouse(),
            _ => {}
        }
        self.said.push(format!("{} defaults", self.kind.name()));
        self.fill(w, cx)?;
        if self.kind == Kind::Graphics && cx.options.fps_limit != prev_fps {
            cx.requests.push(Request::WriteKey {
                section: crate::client_options::REDEMPTION.into(),
                key: "FpsLimit".into(),
                value: cx.options.fps_limit.to_string(),
            });
            changed(cx);
            cx.requests.push(Request::Reinit);
        } else {
            changed(cx);
        }
        Ok(())
    }

    /// : the autopause check boxes into the options (the screen's close).
    fn read_back(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        for &(tag, field) in self.kind.toggles() {
            if let (Some(c), Field::Feedback(b)) = (self.p.get(tag), field) {
                let on = w.r32(c + button::TOGGLE_FLAGS)? & 1 != 0;
                cx.options.set_feedback_bit(b, on);
            }
        }
        changed(cx);
        Ok(())
    }

    fn close(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<Act> {
        if self.kind == Kind::Autopause {
            self.read_back(w, cx)?;
        }
        if self.kind == Kind::Graphics && std::mem::take(&mut self.reinit) {
            // CSWGuiOptionsGraphics::virtual method: after popping, with the flag
            // set, "Disable Vertex Buffer Objects" is read (twice) and "Disable Write-Only VBO" around ReInitAurora (the
            // OpenGL buffers they switch wgpu has none of: logged, not applied).
            let v = cx.options.vbo;
            let shown = |x: Option<i32>| x.map_or("not set".to_string(), |v| v.to_string());
            self.said.push(format!("Disable Vertex Buffer Objects {}, Disable Write-Only VBO {} (OpenGL buffers: none here)", shown(v.disable[0]), shown(v.write_only)));
            self.said.push("the renderer restarts (ReInitAurora)".into());
            cx.requests.push(Request::Reinit);
        }
        self.flush(cx);
        Ok(Act::Close)
    }

    fn flush(&mut self, cx: &mut OCtx) {
        for s in self.said.drain(..) {
            cx.log.push(format!("options {}: {s}", self.kind.name()));
        }
    }

    /// A check box was picked (the handler of its 0x27 or 0x2d event).
    fn toggled(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, c: u32) -> Res<()> {
        if let Some(i) = self.rows.as_ref().and_then(|r| r.rows.iter().position(|&r| r == c)) {
            if let Some(item) = FEEDBACK_ITEMS.get(i) {
                let bit = item.0;
                cx.options.set_feedback_bit(bit, !cx.options.feedback_bit(bit));
                Self::set_toggle(w, c, cx.options.feedback_bit(bit))?;
                self.said.push(format!("{} {}", tag_of_feedback(i), on_off(cx.options.feedback_bit(bit))));
            } else {
                cx.options.wait_on_load_screen = !cx.options.wait_on_load_screen;
                Self::set_toggle(w, c, cx.options.wait_on_load_screen)?;
                self.said.push(format!("wait on load screen {}", on_off(cx.options.wait_on_load_screen)));
                cx.requests.push(Request::WriteKey {
                    section: crate::client_options::REDEMPTION.into(),
                    key: "WaitOnLoadScreen".into(),
                    value: if cx.options.wait_on_load_screen { "1" } else { "0" }.into(),
                });
            }
            changed(cx);
            return Ok(());
        }
        let Some(tag) = self.p.tag(c).map(str::to_string) else { return Ok(()) };
        let Some(&(_, field)) = self.kind.toggles().iter().find(|t| t.0 == tag) else { return Ok(()) };
        if self.kind == Kind::Autopause {
            // The autopause check boxes keep their state in the widget until the screen closes.
            return Ok(());
        }
        field.flip(cx);
        Self::set_toggle(w, c, field.get(cx.options))?;
        if matches!(field, Field::ForceSpeed) {
            // ends with = 1: the Graphics screen restarts the renderer when it closes.
            self.reinit = true;
        }
        self.said.push(format!("{tag} {}", on_off(field.get(cx.options))));
        if let Field::ReverseButtons = field {
            // writes the key to swkotor2.ini at once.
            cx.requests.push(Request::WriteKey { section: crate::client_options::GAME.into(), key: "Reverse Mouse Buttons".into(), value: cx.options.reverse_buttons.to_string() });
        }
        changed(cx);
        Ok(())
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

fn tag_of_feedback(i: usize) -> &'static str {
    ["hide unequippable", "tutorial popups", "subtitles", "mini map", "floating numbers", "status summary", "hide quick menu buttons", "tooltips"][i]
}

impl OptScreen for OptionsScreen {
    fn resumed(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        if self.kind == Kind::Graphics {
            self.fill(w, cx)?;
            changed(cx);
        }
        Ok(())
    }

    fn panel(&self) -> &Panel {
        &self.p
    }

    /// The controls, with the feedback list's items as ITEM0 .. ITEM7 (for the steps and the clicks).
    fn controls(&self) -> crate::gui::Controls {
        let mut c = self.p.controls.clone();
        if let Some(r) = &self.rows {
            c.extend(r.rows.iter().enumerate().map(|(i, &r)| (format!("ITEM{i}"), Class::Toggle, r)));
        }
        c
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        self.fill(w, cx)?;
        if self.kind == Kind::Feedback {
            // : the first item described.
            self.describe(w, FEEDBACK_ITEMS[0].2)?;
        }
        if self.kind == Kind::Graphics {
            changed(cx);
        }
        cx.log.push(format!("options {} up", self.kind.name()));
        Ok(())
    }

    /// The sliders' 0x27 handlers: a changed value is the option.
    fn update(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        let mut any = false;
        for (i, &(tag, slide)) in self.kind.sliders().iter().enumerate() {
            let Some(c) = self.p.get(tag) else { continue };
            let v = w.ri32(c + slider::CUR)?;
            if v != self.seen[i] {
                self.seen[i] = v;
                let max = w.ri32(c + slider::MAX)?;
                slide.set(cx, v, max);
                match slide {
                    Slide::Gamma => self.said.push(format!("gamma {:.4} (brightness {v})", ClientOptions::slider_gamma(v, max))),
                    _ => self.said.push(format!("{tag} {v}")),
                }
                any = true;
            }
        }
        if any {
            changed(cx);
        }
        // / (events 0 and 1 of the gamma slider): the slider's highlight flag
        // is set while the mouse is on it.
        if self.kind == Kind::Graphics
            && let Some(slider) = self.p.get("SLI_GAMMA")
        {
            let hover = w.r32(w.manager + tsl_gui::obj::manager::HOVER)?;
            w.wbits(slider + SLIDER_HIGHLIGHT, 1, u32::from(hover == slider))?;
        }
        // The list's items' event 0: the description follows the item under the mouse.
        if let Some(list) = self.rows.as_ref().map(|r| r.list) {
            let hover = w.r32(w.manager + tsl_gui::obj::manager::HOVER)?;
            if hover == list
                && let Some(item) = self.item_under_mouse(w, list)?
                && self.last_item != item
            {
                self.last_item = item;
                let strref = w.r32(item + control::CUSTOM)?;
                self.describe(w, strref)?;
            }
        }
        self.flush(cx);
        Ok(())
    }

    /// virtual method: Back and the back keys pop the screen (0x28, 0x2e), 0x2a is Default, 0x2d
    /// flips the active check box, the arrow keys step the difficulty.
    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, event: u32) -> Res<Act> {
        match event {
            EV_BACK | 0x2e => return self.close(w, cx),
            0x2a => {
                self.defaults(w, cx)?;
                self.flush(cx);
                return Ok(Act::Done);
            }
            0x2d => {
                let active = w.r32(self.p.panel + tsl_gui::obj::panel::ACTIVE)?;
                if self.kind == Kind::Graphics && self.p.tag(active) == Some("BTN_FPSLIMIT") {
                    self.step_fps_limit_option(w, cx, true)?;
                    self.flush(cx);
                } else if let Some(item) = self.item_of(w, active)? {
                    self.toggled(w, cx, item)?;
                    self.flush(cx);
                } else if active != 0 && self.p.class(active) == Some(Class::Toggle) {
                    if self.kind == Kind::Autopause {
                        let now = w.r32(active + button::TOGGLE_FLAGS)? & 1;
                        Self::set_toggle(w, active, now == 0)?;
                    } else {
                        self.toggled(w, cx, active)?;
                    }
                    self.flush(cx);
                }
                return Ok(Act::Done);
            }
            0x2f | 0x3f | 0x30 | 0x40 if self.kind == Kind::Gameplay => {
                let active = w.r32(self.p.panel + tsl_gui::obj::panel::ACTIVE)?;
                if self.p.tag(active) == Some("BTN_DIFFICULTY") {
                    self.step_difficulty(w, cx, matches!(event, 0x30 | 0x40))?;
                    self.flush(cx);
                    return Ok(Act::Done);
                }
            }
            0x2f | 0x3f | 0x30 | 0x40 if self.kind == Kind::Graphics => {
                let active = w.r32(self.p.panel + tsl_gui::obj::panel::ACTIVE)?;
                if self.p.tag(active) == Some("BTN_FPSLIMIT") {
                    self.step_fps_limit_option(w, cx, matches!(event, 0x30 | 0x40))?;
                    self.flush(cx);
                    return Ok(Act::Done);
                }
            }
            _ => {}
        }
        Ok(Act::Pass)
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, c: u32) -> Res<Act> {
        let tag = self.p.tag(c).unwrap_or("").to_string();
        let act = match tag.as_str() {
            "BTN_BACK" => return self.close(w, cx),
            "BTN_DEFAULT" => {
                self.defaults(w, cx)?;
                Act::Done
            }
            "BTN_DIFFLEFT" | "BTN_DIFFRIGHT" => {
                self.step_difficulty(w, cx, tag == "BTN_DIFFRIGHT")?;
                Act::Done
            }
            "BTN_MOUSE" => Act::Options(Kind::Mouse),
            "BTN_KEYMAP" => Act::Options(Kind::KeyMap),
            "BTN_RESOLUTION" if self.in_game => {
                // : a message box (the in-game GUI's, string 0x1c431) instead.
                let text = String::from_utf8_lossy(&w.host.talk(0x1c431)).into_owned();
                self.said.push(format!("resolution can't change in game: {text:?}"));
                Act::Done
            }
            "BTN_RESOLUTION" => Act::Options(Kind::Resolution),
            "BTN_ADVANCED" => Act::Options(if self.kind == Kind::Sound { Kind::SoundAdvanced } else { Kind::GraphicsAdvanced }),
            "BTN_FPSLIMIT" => {
                self.step_fps_limit_option(w, cx, true)?;
                Act::Done
            }
            _ => {
                // A check box (the 0x27 event after the widget flipped itself) or a list item.
                if let Some(item) = self.item_of(w, c)? {
                    self.toggled(w, cx, item)?;
                } else if self.p.class(c) == Some(Class::Toggle) {
                    if self.kind == Kind::Autopause {
                        return Ok(Act::Done);
                    }
                    self.toggled(w, cx, c)?;
                }
                Act::Done
            }
        };
        self.flush(cx);
        Ok(act)
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, c: u32) -> Res<()> {
        if self.p.tag(c) == Some("BTN_DIFFICULTY") {
            set_difficulty_hover(w, &self.p, true)?;
            self.difficulty_hovered = true;
            self.show_difficulty(w, cx)?;
            return self.describe(w, 0xa519);
        }
        if self.difficulty_hovered {
            set_difficulty_hover(w, &self.p, false)?;
            self.difficulty_hovered = false;
        }
        // A list's item under the mouse (the list is the hover, its selection the item).
        let c = match self.item_under_mouse(w, c)? {
            Some(item) => item,
            None => c,
        };
        if self.p.tag(c).is_none() && !self.rows.as_ref().is_some_and(|r| r.rows.contains(&c)) {
            return Ok(());
        }
        let strref = w.r32(c + control::CUSTOM)?;
        if strref != 0 {
            self.describe(w, strref)?;
        }
        Ok(())
    }

    /// The controls' event 1: BTN_DIFFICULTY's, whether the hover
    /// went to another control or to the panel's empty space.
    fn left(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut OCtx, c: u32) -> Res<()> {
        if self.p.tag(c) == Some("BTN_DIFFICULTY") {
            set_difficulty_hover(w, &self.p, false)?;
            self.difficulty_hovered = false;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options_effects::Effect;

    fn effects(requests: &mut Vec<Request>) -> Vec<Effect> {
        std::mem::take(requests).into_iter().flat_map(|r| if let Request::Effects(e) = r { e } else { Vec::new() }).collect()
    }

    #[test]
    fn the_handlers_make_their_setters_calls() {
        let (mut tables, mut log, mut requests, mut options) = (Default::default(), Vec::new(), Vec::new(), ClientOptions::default());
        let mut cx = OCtx { tables: &mut tables, log: &mut log, requests: &mut requests, options: &mut options };
        cx.options.shadows = 1;
        cx.options.soft_shadows = 1;
        Field::Shadows.flip(&mut cx);
        assert_eq!((cx.options.shadows, cx.options.soft_shadows), (0, 0));
        assert_eq!(effects(cx.requests), [Effect::Shadows(false), Effect::SoftShadows(false), Effect::SoftShadows(false)]);
        Field::Shadows.flip(&mut cx);
        assert_eq!(effects(cx.requests), [Effect::Shadows(true)]);
        Field::Grass.flip(&mut cx);
        assert_eq!((cx.options.grass, effects(cx.requests)), (0, vec![Effect::Grass(false)]));
        Field::Game(game::AUTO_LEVEL_UP).flip(&mut cx);
        assert_eq!((cx.options.game_bit(game::AUTO_LEVEL_UP), effects(cx.requests)), (true, vec![Effect::PartyLevelUp]));
        Field::Game(game::AUTO_LEVEL_UP).flip(&mut cx);
        assert!(effects(cx.requests).is_empty() && !cx.options.game_bit(game::AUTO_LEVEL_UP));
        Slide::Music.set(&mut cx, 55, 100);
        Slide::Movie.set(&mut cx, 30, 100);
        assert_eq!((cx.options.music, cx.options.movie), (55, 30));
        assert_eq!(effects(cx.requests), [Effect::Music(0.55)]);
        // The force speed box: on sets the frame buffer, off clears the two flags.
        cx.options.force_speed = false;
        Field::ForceSpeed.flip(&mut cx);
        assert_eq!((cx.options.force_speed, cx.options.frame_buffer, effects(cx.requests)), (true, 1, vec![Effect::FrameBuffer(true)]));
        Field::ForceSpeed.flip(&mut cx);
        assert_eq!((cx.options.force_speed, effects(cx.requests)), (false, vec![Effect::ForceSpeedOff]));
    }

    #[test]
    fn the_description_items_are_made_like_the_prototype() {
        let Some(game) = tsl_render::steam_install() else { return };
        for (width, scale) in [(1280u32, 1.0f64), (2560, 1.5), (3072, 2.0)] {
            assert_eq!(f64::from(tsl_render::gui_areatrans::scale(width as i32)), scale);
            let mut w = crate::gui::Gui::world(&game, None, width, 720).expect("the GUI's world");
            for kind in [Kind::Gameplay, Kind::Autopause] {
                let s = OptionsScreen::new(&mut w, kind, false).unwrap();
                let list = s.p.get(kind.desc_tag()).expect("the list");
                let proto = w.r32(list + tsl_gui::obj::listbox::PROTO).unwrap();
                let pe: Vec<i32> = (0..4).map(|i| w.ri32(proto + 4 + 4 * i).unwrap()).collect();
                let le: Vec<i32> = (0..4).map(|i| w.ri32(s.desc.label + 4 + 4 * i).unwrap()).collect();
                let height = if kind == Kind::Gameplay { (f64::from(pe[3]) * scale) as i32 } else { pe[3] };
                assert_eq!(le, [pe[0], pe[1], pe[2], height], "{kind:?} at {width}");
                if kind == Kind::Gameplay {
                    assert_eq!(w.r8(list + tsl_gui::obj::listbox::SOUND).unwrap(), 1);
                }
                // : the glyphs 0x11 ('b') and 0x13 ('y') and a space before the two buttons' texts.
                for (tag, key) in [("BTN_BACK", 0x62u8), ("BTN_DEFAULT", 0x79)] {
                    let b = s.p.get(tag).expect(tag);
                    let text = w.exo_get(gui_menu::text_params(Class::Button, b)).unwrap();
                    assert!(text.starts_with(tsl_items::create::key_hint(key)) && text.len() > 2, "{tag}: {text:?}");
                }
            }
        }
    }

    #[test]
    fn graphics_fps_limit_button_has_zero_overlap_and_cycles_live() {
        let Some(game) = tsl_render::steam_install() else { return };
        for (width, height) in [(1280u32, 720u32), (2560, 1440)] {
            let mut w = crate::gui::Gui::world(&game, None, width, height).expect("GUI world");
            let mut s = OptionsScreen::new(&mut w, Kind::Graphics, true).expect("Graphics screen");
            let btn_fps = s.p.get("BTN_FPSLIMIT").expect("BTN_FPSLIMIT created");
            let fps_ext = gui_menu::extent_of(&mut w, btn_fps + control::EXTENT).unwrap();
            assert!(fps_ext[2] > 0 && fps_ext[3] > 0, "BTN_FPSLIMIT has non-zero size at {width}x{height}");

            // Must sit strictly inside LBL_BAR4 with zero overlap against every sibling control.
            let bar4 = gui_menu::extent_of(&mut w, s.p.get("LBL_BAR4").unwrap() + control::EXTENT).unwrap();
            assert!(
                fps_ext[0] >= bar4[0]
                    && fps_ext[1] >= bar4[1]
                    && fps_ext[0] + fps_ext[2] <= bar4[0] + bar4[2]
                    && fps_ext[1] + fps_ext[3] <= bar4[1] + bar4[3],
                "BTN_FPSLIMIT {fps_ext:?} must fit cleanly inside LBL_BAR4 {bar4:?} at {width}x{height}"
            );
            let overlaps = |a: [i32; 4], b: [i32; 4]| {
                a[0] < b[0] + b[2] && a[0] + a[2] > b[0] && a[1] < b[1] + b[3] && a[1] + a[3] > b[1]
            };
            for tag in [
                "SLI_GAMMA",
                "LBL_GAMMA",
                "CB_SHADOWS",
                "CB_GRASS",
                "CB_FORCESPEED",
                "BTN_RESOLUTION",
                "BTN_ADVANCED",
                "BTN_DEFAULT",
                "BTN_BACK",
                "LB_DESC",
            ] {
                if let Some(other) = s.p.get(tag) {
                    let o_ext = gui_menu::extent_of(&mut w, other + control::EXTENT).unwrap();
                    assert!(!overlaps(fps_ext, o_ext), "BTN_FPSLIMIT {fps_ext:?} overlaps {tag} {o_ext:?} at {width}x{height}");
                }
            }

            // Navigation links wire CB_FORCESPEED (or CB_GRASS) <-> BTN_FPSLIMIT <-> BTN_RESOLUTION cleanly.
            let anchor = s.p.get("CB_FORCESPEED").or_else(|| s.p.get("CB_GRASS")).unwrap();
            let btn_res = s.p.get("BTN_RESOLUTION").unwrap();
            assert_eq!(w.r32(anchor + navigable::DOWN).unwrap(), btn_fps);
            assert_eq!(w.r32(btn_fps + navigable::UP).unwrap(), anchor);
            assert_eq!(w.r32(btn_fps + navigable::DOWN).unwrap(), btn_res);
            assert_eq!(w.r32(btn_res + navigable::UP).unwrap(), btn_fps);

            // Live click cycling, Left/Right stepping, hover description, INI WriteKey, Reinit, and Default reset.
            let (mut tables, mut log, mut requests, mut options) = (Default::default(), Vec::new(), Vec::new(), ClientOptions::default());
            let mut cx = OCtx { tables: &mut tables, log: &mut log, requests: &mut requests, options: &mut options };
            s.opened(&mut w, &mut cx).unwrap();
            assert_eq!(w.exo_get(gui_menu::text_params(Class::Button, btn_fps)).unwrap(), b"FPS Limit: Unlimited");

            // Hover updates LB_DESC with FPS limit description.
            s.hovered(&mut w, &mut cx, btn_fps).unwrap();
            let desc_txt = w.exo_get(gui_menu::text_params(Class::Label, s.desc.label)).unwrap();
            assert!(String::from_utf8_lossy(&desc_txt).contains("30, 60, 120, 144, or Unlimited"));

            // Click cycles 0 -> 30 -> 60 -> 120 -> 144 -> 0, emitting WriteKey + Reinit every step.
            for (want_fps, want_label) in [(30, "FPS Limit: 30"), (60, "FPS Limit: 60"), (120, "FPS Limit: 120"), (144, "FPS Limit: 144"), (0, "FPS Limit: Unlimited")] {
                cx.requests.clear();
                s.clicked(&mut w, &mut cx, btn_fps).unwrap();
                assert_eq!(cx.options.fps_limit, want_fps);
                assert_eq!(w.exo_get(gui_menu::text_params(Class::Button, btn_fps)).unwrap(), want_label.as_bytes());
                assert!(
                    cx.requests.iter().any(|r| matches!(r, Request::WriteKey { section, key, value } if section == crate::client_options::REDEMPTION && key == "FpsLimit" && value == &want_fps.to_string())),
                    "must emit WriteKey FpsLimit={want_fps}"
                );
                assert!(cx.requests.iter().any(|r| matches!(r, Request::Reinit)), "must trigger live Reinit on FPS Limit change");
            }

            // Left arrow when active steps backward (0 -> 144); Default resets back to 0 (Unlimited).
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, s.p.panel, &[btn_fps, 0]).unwrap();
            w.reset_scratch();
            cx.requests.clear();
            s.input(&mut w, &mut cx, 0x2f).unwrap();
            assert_eq!(cx.options.fps_limit, 144);
            cx.requests.clear();
            s.clicked(&mut w, &mut cx, s.p.get("BTN_DEFAULT").unwrap()).unwrap();
            assert_eq!(cx.options.fps_limit, 0);
            assert_eq!(w.exo_get(gui_menu::text_params(Class::Button, btn_fps)).unwrap(), b"FPS Limit: Unlimited");
            assert!(cx.requests.iter().any(|r| matches!(r, Request::Reinit)));
        }
    }
}
