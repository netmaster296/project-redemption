//! The new game standalone: the main menu's New
//! Game, the class selection, the character generation's panels and screens, drawn and
//! hit-tested by the game's GUI code (tsl-gui) as the HUD and the conversation window are, and
//! "Play": the character file the game writes and the start in 001ebo.
//!
//! Each screen is built as its constructor builds it (the.gui, the controls by tag in the
//! constructor's order, its LoadControl flags) and added to the manager with the flags the game
//! uses; each handler is the game's (named by address). The character's values are tsl-world's
//! chargen.rs; this file only shows them and routes the input:
//!
//! - **main menu** (mainmenu8x6_p): BTN_NEWGAME is (the class selection added
//! with AddPanel(2, 1))
//! - **attributes**: the point buy
//! - **skills**
//! - **feats**
//!
//! Input: the game's buttons fire their events through AddEvent's handlers; here the handlers are
//! called by the control the click or the highlight is on (`clicked`, `hovered`): what the
//! framework hands the game's handler (event 0x27 for a click, 0 for the highlight) is the same.
//! The message boxes the game raises (CSWGuiMessageBox, the in-game GUI's) are drawn over the
//! screen (modal: AddPanel(1, 1)) and answered by their OK and Cancel, Enter and Escape
//! (`message_key`); the mouse reaches these screens through the manager (gui.rs `manager_mouse`).

use std::collections::HashMap;

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{control, text};
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};
use tsl_world::chargen::{self, Character, PointBuy, Portrait, Rand, Tables};

use crate::gui::{Controls, ResHost};

const F_ADD_PANEL: u32 = 0x0041_0530;
const F_REMOVE_PANEL: u32 = 0x0041_0670;
const F_SET_TEXT: u32 = 0x0041_6e30;
const F_SET_STRREF: u32 = 0x0041_6ea0;
const F_SET_COLOR: u32 = 0x0041_7010;
const F_SET_DEFAULT_COLOR: u32 = 0x0041_7140;
const F_BORDER_SET_FILL: u32 = 0x0041_4840;
const F_BORDER_SET_PULSING: u32 = 0x0041_49f0;
const F_PANEL_SET_ACTIVE: u32 = 0x0040_ec00;
const F_TEXT_IDEAL_HEIGHT: u32 = 0x0041_7840;
const F_TEXT_LINE_HEIGHT: u32 = 0x0041_78b0;
const F_LB_CLEAR: u32 = 0x0041_d290;
const F_LB_SET_ITEMS_ARRAY: u32 = 0x0041_fd90;
const F_LB_SELECT_CONTROL: u32 = 0x0041_e9a0;
const F_LB_BAR_EXTENT: u32 = 0x0041_d810;
const F_LB_TEXT_MODE: u32 = 0x0041_e790;
const F_PANEL_CENTER: u32 = 0x0040_ea00;
const F_SET_FONT_RENAME: u32 = 0x0041_6e10;
const F_EDIT_SET_VALUE: u32 = 0x0041_7dd0;
const F_EDIT_ADD_CHAR: u32 = 0x0041_7c80;
const F_EDIT_REMOVE_LAST: u32 = 0x0041_7b30;
/// Control dispatch table slots: SetExtent, the highlight (LabelHilight), SetEnabled, Initialize like.
const V_SET_EXTENT: u32 = 0x04;
const V_HIGHLIGHT: u32 = 0x40;
const V_SET_ENABLED: u32 = 0x88;
const V_SELECT_ON_LEFT_CLICK: u32 = 0xa4;
const V_INITIALIZE_LIKE: u32 = 0x98;

const DARK: [f32; 3] = [0.05, 0.35, 0.27];
const LIGHT: [f32; 3] = [0.7, 0.7, 0.6];
const GREEN: [f32; 3] = [0.1, 0.7, 0.55];
const ORANGE: [f32; 3] = [0.95, 0.66, 0.3];

/// The main menu's controls and those
/// its constructor hides.
const MAIN_MENU: [&str; 12] = ["LB_MODULES", "BTN_EXIT", "BTN_WARP", "LBL_3DVIEW", "BTN_NEWGAME", "BTN_LOADGAME", "BTN_MOVIES", "BTN_MUSIC", "BTN_OPTIONS", "LBL_NEWCONTENT", "LBL_GAMELOGO", "LBL_MENUBG"];
const MAIN_MENU_HIDDEN: [&str; 3] = ["LB_MODULES", "BTN_WARP", "LBL_NEWCONTENT"];

/// The main panel's controls, in its order.
const MAINCG: [&str; 34] = [
    "MAIN_TITLE_LBL",
    "LBL_NAME",
    "LBL_CLASS",
    "STR_LBL",
    "DEX_LBL",
    "CON_LBL",
    "INT_LBL",
    "WIS_LBL",
    "CHA_LBL",
    "STR_AB_LBL",
    "DEX_AB_LBL",
    "CON_AB_LBL",
    "INT_AB_LBL",
    "WIS_AB_LBL",
    "CHA_AB_LBL",
    "NEW_WILL_LBL",
    "NEW_REFL_LBL",
    "NEW_FORT_LBL",
    "LBL_BEVEL_L",
    "LBL_BEVEL_M",
    "LBL_BEVEL_R",
    "LBL_FORTITUDE",
    "LBL_REFLEX",
    "LBL_WILL",
    "LBL_VIT",
    "LBL_DEF",
    "MODEL_LBL",
    "PORTRAIT_LBL",
    "LBL_STATSBACK",
    "LBL_STATSBORDER",
    "LBL_PORTBORDER",
    "LBL_VIT_NAME",
    "LBL_DEF_NAME",
    "LBL_BAR1",
];

/// The attributes screen's rows (STR, DEX, CON, WIS, INT, CHA) by their tags' prefix.
const ABILITY_ROWS: [&str; 6] = ["STR", "DEX", "CON", "WIS", "INT", "CHA"];
/// Their descriptions.
const ABILITY_DESCRIPTIONS: [u32; 6] = [0xde, 0xdf, 0xe0, 0xe1, 0xe2, 0xe3];
/// The skills screen's rows, skill by skill (skills.2da's order): the POINTS_BTN/LBL prefix and
/// the minus/plus prefix.
const SKILL_ROWS: [(&str, &str); 8] = [
    ("COMPUTER_USE", "COM"),
    ("DEMOLITIONS", "DEM"),
    ("STEALTH", "STE"),
    ("AWARENESS", "AWA"),
    ("PERSUADE", "PER"),
    ("REPAIR", "REP"),
    ("SECURITY", "SEC"),
    ("TREAT_INJURY", "TRE"),
];

/// A screen up: what it is, its panel and its controls by tag.
pub struct Screen {
    pub kind: Kind,
    pub panel: u32,
    pub controls: Controls,
    /// Controls the screen makes in code (not from the .gui): the description list boxes'
    /// item labels.
    extra: Vec<(String, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    MainMenu,
    ClassSel,
    MainCg,
    QuickOrCustom,
    Quick,
    Custom,
    Portrait,
    Abilities,
    Skills,
    Feats,
    Name,
    /// A message box (CSWGuiMessageBox) over the front screen.
    Message,
    /// The feats pop-up (CSWGuiSkillInfoBox, gui_skillinfo.rs) over the front screen.
    SkillInfo,
    /// The level up (gui_levelup.rs): CSWGuiLevelUpCharGen's main panel, CSWGuiLevelUpPanel,
    /// CSWGuiPowersLevelUp.
    LevelUpMain,
    LevelUpPanel,
    Powers,
}

/// What a message box's OK goes on to (its callback).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Confirm {
    /// : the skills screen's OK with points left.
    SkillsAccept,
    PanelCancel,
}

impl Screen {
    pub fn get(&self, tag: &str) -> Option<u32> {
        self.controls.iter().find(|c| c.0 == tag).map(|c| c.2).or_else(|| self.extra.iter().find(|c| c.0 == tag).map(|c| c.1))
    }

    fn class_of(&self, tag: &str) -> Class {
        self.controls.iter().find(|c| c.0 == tag).map_or(Class::Label, |c| c.1)
    }

    fn tag_of(&self, c: u32) -> Option<&str> {
        self.controls.iter().find(|x| x.2 == c).map(|x| x.0.as_str())
    }
}

/// The text parameters' offset in a control of `class` (its CSWGuiText + 0x18).
fn text_params(class: Class) -> Option<u32> {
    let t = match class {
        Class::Label | Class::LabelHilight => tsl_gui::obj::label::TEXT,
        Class::Button | Class::Toggle => tsl_gui::obj::button::TEXT,
        Class::Editbox => tsl_gui::obj::editbox::TEXT,
        _ => return None,
    };
    Some(t + text::PARAMS)
}

/// The border's parameters (for SetFillImage).
fn border_params(class: Class) -> Option<u32> {
    let b = match class {
        Class::Label | Class::LabelHilight => tsl_gui::obj::label::BORDER,
        Class::Button | Class::Toggle => tsl_gui::obj::button::BORDER,
        _ => return None,
    };
    Some(b + tsl_gui::obj::border::PARAMS)
}

/// The .gui's controls by TAG: their CONTROLTYPE's class (every control of the CONTROLS list,
/// children included; the list boxes' PROTOITEM and SCROLLBAR aren't controls of the panel).
fn control_classes(host: &mut ResHost, gui: &str) -> HashMap<String, Class> {
    use tsl_formats::gff::{Gff, Value};
    let mut out = HashMap::new();
    let Some(data) = host.res.read(gui, "gui").ok().flatten() else { return out };
    let Ok(gff) = Gff::parse(&data) else { return out };
    if let Some(Value::List(list)) = gff.root.get("CONTROLS") {
        for s in list {
            // CONTROLTYPE 12 is the edit box (CSWGuiEditbox), which of_control_type leaves out.
            if let (Some(Value::String(tag)), Some(kind)) = (s.get("TAG"), s.get("CONTROLTYPE").and_then(Value::as_int))
                && let Some(class) = if kind == 12 { Some(Class::Editbox) } else { Class::of_control_type(kind as u32) }
            {
                out.insert(tag.to_ascii_uppercase(), class);
            }
        }
    }
    out
}

/// Members whose class isn't the .gui's CONTROLTYPE: (the .gui, the tag, the member's class).
const MEMBERS: [(&str, &str, Class); 1] = [("NAME_p", "NAME_BOX_EDIT", Class::Editbox)];

/// A screen loaded as its constructor loads it: StartLoadFromLayout(`gui`, `start`), each tag
/// in order with LoadControl(tag, 1, 1) into a control of its .gui class, StopLoadFromLayout.
fn load(w: &mut MemWorld<ResHost>, kind: Kind, gui: &str, start: (u32, u32), tags: &[String]) -> Res<Screen> {
    let classes = control_classes(&mut w.host, gui);
    let p = w.new_panel()?;
    w.start_load(p, gui, start.0, start.1)?;
    let mut controls = Vec::new();
    for tag in tags {
        // The constructor's member decides the class (the name's edit box is a label in the .gui).
        let member = MEMBERS.iter().find(|(g, t, _)| g.eq_ignore_ascii_case(gui) && *t == tag.as_str()).map(|m| m.2);
        let class = member.or_else(|| classes.get(&tag.to_ascii_uppercase()).copied()).unwrap_or(Class::Label);
        let c = w.new_control(class)?;
        w.load_control(p, c, tag, 1, 1)?;
        controls.push((tag.clone(), class, c));
    }
    w.stop_load(p)?;
    w.reset_scratch();
    Ok(Screen { kind, panel: p, controls, extra: Vec::new() })
}

fn tags(list: &[&str]) -> Vec<String> {
    list.iter().map(|t| t.to_string()).collect()
}

/// The screen-editing helpers, by tag.
struct Edit<'a> {
    w: &'a mut MemWorld<ResHost>,
}

impl Edit<'_> {
    fn text(&mut self, s: &Screen, tag: &str, value: &[u8]) -> Res<()> {
        let (Some(c), Some(p)) = (s.get(tag), text_params(s.class_of(tag))) else { return Ok(()) };
        self.text_at(c + p, value)
    }

    fn text_at(&mut self, params: u32, value: &[u8]) -> Res<()> {
        let at = self.w.scratch(8)?;
        self.w.exo_init(at, value)?;
        self.w.tcall(F_SET_TEXT, params, &[at])?;
        self.w.reset_scratch();
        Ok(())
    }

    fn strref(&mut self, s: &Screen, tag: &str, strref: u32) -> Res<()> {
        let (Some(c), Some(p)) = (s.get(tag), text_params(s.class_of(tag))) else { return Ok(()) };
        self.w.tcall(F_SET_STRREF, c + p, &[strref])?;
        self.w.reset_scratch();
        Ok(())
    }

    fn color(&mut self, s: &Screen, tag: &str, rgb: [f32; 3]) -> Res<()> {
        let (Some(c), Some(p)) = (s.get(tag), text_params(s.class_of(tag))) else { return Ok(()) };
        self.color_at(c + p, rgb, F_SET_COLOR)
    }

    fn default_color(&mut self, s: &Screen, tag: &str, rgb: [f32; 3]) -> Res<()> {
        let (Some(c), Some(p)) = (s.get(tag), text_params(s.class_of(tag))) else { return Ok(()) };
        self.color_at(c + p, rgb, F_SET_DEFAULT_COLOR)
    }

    fn color_at(&mut self, params: u32, rgb: [f32; 3], f: u32) -> Res<()> {
        let v = self.w.scratch(12)?;
        for (i, x) in rgb.iter().enumerate() {
            self.w.wf32(v + 4 * i as u32, *x)?;
        }
        self.w.tcall(f, params, &[v])?;
        self.w.reset_scratch();
        Ok(())
    }

    /// The text's pulsing bit.
    fn pulse(&mut self, s: &Screen, tag: &str, on: bool) -> Res<()> {
        let (Some(c), Some(p)) = (s.get(tag), text_params(s.class_of(tag))) else { return Ok(()) };
        let flags = c + p - text::PARAMS + text::FLAGS;
        self.w.wbits(flags, 0x40, if on { 0x40 } else { 0 })
    }

    fn visible(&mut self, s: &Screen, tag: &str, on: bool) -> Res<()> {
        let Some(c) = s.get(tag) else { return Ok(()) };
        self.w.wbits(c + control::FLAGS, control::VISIBLE, if on { control::VISIBLE } else { 0 })
    }

    fn enabled(&mut self, s: &Screen, tag: &str, on: bool) -> Res<()> {
        let Some(c) = s.get(tag) else { return Ok(()) };
        self.w.vcall(c, V_SET_ENABLED, &[on as u32])?;
        self.w.reset_scratch();
        Ok(())
    }

    /// A label's border fill image (CSWGuiBorderParams::SetFillImage).
    fn fill(&mut self, s: &Screen, tag: &str, texture: &[u8]) -> Res<()> {
        let (Some(c), Some(b)) = (s.get(tag), border_params(s.class_of(tag))) else { return Ok(()) };
        let r = self.w.scratch(16)?;
        self.w.write(r, &tsl_gui::funcs::draw::resref_of(texture))?;
        self.w.tcall(F_BORDER_SET_FILL, c + b, &[r, 0])?;
        self.w.reset_scratch();
        Ok(())
    }

    /// The highlight border's pulsing (SetPulsingAlpha(1, 1, 0) on a button's HILIGHT).
    fn pulse_highlight(&mut self, s: &Screen, tag: &str) -> Res<()> {
        let Some(c) = s.get(tag) else { return Ok(()) };
        self.w.tcall(F_BORDER_SET_PULSING, c + tsl_gui::obj::button::HILIGHT + tsl_gui::obj::border::PARAMS, &[1, 1, 0])?;
        Ok(())
    }

    /// The control's HIGHLIGHTS bit cleared (the constructors' `flags &= ~4` on BTN_BACK).
    fn no_highlight(&mut self, s: &Screen, tag: &str) -> Res<()> {
        let Some(c) = s.get(tag) else { return Ok(()) };
        self.w.wbits(c + control::FLAGS, control::HIGHLIGHTS, 0)
    }

    fn active(&mut self, s: &Screen, tag: &str) -> Res<()> {
        let Some(c) = s.get(tag) else { return Ok(()) };
        self.w.tcall(F_PANEL_SET_ACTIVE, s.panel, &[c, 0])?;
        self.w.reset_scratch();
        Ok(())
    }

    /// A description list box in text mode: the
    /// screen's item label takes the text, is made as tall as the text, and is the box's only
    /// item.
    fn description(&mut self, s: &Screen, list: &str, item: &str, value: &[u8]) -> Res<()> {
        let (Some(lb), Some(label)) = (s.get(list), s.get(item)) else { return Ok(()) };
        let params = label + tsl_gui::obj::label::TEXT + text::PARAMS;
        self.text_at(params, value)?;
        self.w.tcall(F_LB_CLEAR, lb, &[])?;
        let mut e = self.w.rext(label + control::EXTENT)?;
        let t = label + tsl_gui::obj::label::TEXT;
        e.height = if value.is_empty() { self.w.tcall(F_TEXT_LINE_HEIGHT, t, &[])? as i32 } else { self.w.tcall(F_TEXT_IDEAL_HEIGHT, t, &[])? as i32 };
        let at = self.w.scratch(16)?;
        self.w.wext(at, e)?;
        self.w.vcall(label, V_SET_EXTENT, &[at])?;
        // The array: one control pointer.
        let items = self.w.scratch(4)?;
        self.w.w32(items, label)?;
        self.w.tcall(F_LB_SET_ITEMS_ARRAY, lb, &[items, 1, 0, 0, 0])?;
        self.w.tcall(F_LB_SELECT_CONTROL, lb, &[label, 0])?;
        self.w.reset_scratch();
        Ok(())
    }

    /// The description box's item label (an unloaded CSWGuiLabel the constructor initializes
    /// like the box's PROTOITEM: dispatch table with alpha 1).
    fn description_item(&mut self, s: &mut Screen, list: &str, item: &str) -> Res<()> {
        let Some(lb) = s.get(list) else { return Ok(()) };
        let proto = self.w.r32(lb + tsl_gui::obj::listbox::PROTO)?;
        if proto == 0 {
            return Ok(());
        }
        let label = self.w.new_control(Class::Label)?;
        self.w.vcall(label, V_INITIALIZE_LIKE, &[proto + control::EXTENT, proto, 1f32.to_bits()])?;
        self.w.reset_scratch();
        s.extra.push((item.to_string(), label));
        Ok(())
    }
}

/// The sub panel the main panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    QuickOrCustom,
    Quick,
    Custom,
}

/// The new game running.
pub struct Chargen {
    pub tables: Tables,
    rand: Rand,
    /// The class selection's six.
    pub chars: Vec<Character>,
    /// The character the main panel edits (a copy of the slot's).
    pub character: Option<Character>,
    pub screens: Vec<Screen>,
    pub mode: Mode,
    pub step: usize,
    portraits: Vec<Portrait>,
    portrait_at: usize,
    /// The attributes screen's point buy and selected row.
    point_buy: Option<PointBuy>,
    ability_row: usize,
    skills_entry: Vec<u8>,
    skill_row: usize,
    /// The feats screen's picker (chargen.rs) and its chart (the CSWGuiSkillFlow blocks, their row items in
    /// LB_FEATS; gui_flow.rs).
    feats: Option<chargen::FeatPicker>,
    feat_flow: flow::FlowList,
    /// The name screen's text.
    pub name: Vec<u8>,
    /// The highlighted class (the class selection's last highlight event).
    class_hover: Option<usize>,
    /// The character file "Play" wrote.
    pub bic: Option<Vec<u8>>,
    /// The main menu's exit.
    pub quit: bool,
    /// What the screens said (message boxes, steps), for the log.
    pub said: Vec<String>,
    /// The rules the 3D views' creatures load with (the views are the GUI world's, gui_scene.rs `Live`);
    /// `views_on` false skips the views (TSL_CHARGEN_VIEWS=0, or no GPU).
    rules: Option<tsl_world::TableSet>,
    pub views_on: bool,
    /// The class buttons' growth timers.
    grow: [f32; 6],
    /// The message box's callback.
    confirm: Option<Confirm>,
    /// The feats pop-up while it is up.
    skill_info: Option<crate::gui_skillinfo::SkillInfo>,
    /// A level up's state (gui_levelup.rs; None in the new game).
    pub levelup: Option<Box<levelup::State>>,
    /// The portrait screen's fidget timer (`rand % 300 / 100 + 1` seconds: virtual method ).
    pub portrait_timer: f32,
    /// The tutorials the screens asked for: no
    /// screen of the viewer draws the tutorial box yet, so they are kept for the log.
    pub tutorials: Vec<u32>,
    /// The input events whose repeat the class selection set.
    pub repeats: Vec<(u32, u32)>,
    pub cg: crate::gui_scene::CgState,
    /// The level up's cancel flag.
    pub cancel_allowed: bool,
    /// The folders emptied (CleanDirectory: the viewer holds no GAMEINPROGRESS: of its own, its stashes are the play
    /// session's).
    pub cleaned: Vec<String>,
}

#[path = "gui_levelup.rs"]
pub mod levelup;

/// The feats and powers flow chart's blocks as the three screens keep them (gui_flow.rs).
#[path = "gui_flow.rs"]
pub(crate) mod flow;

/// The screens' handlers on the game's own event numbers (tsl_render::chargen_events applied).
#[path = "gui_chargen_events.rs"]
mod events;

/// tsl_render::chargen_panels_lifted's bodies run over the screens' controls (the step lists, the quick or custom
/// panel's description).
#[path = "gui_chargen_bridge.rs"]
pub(crate) mod lift;

fn stop_string(e: tsl_gui::world::Stop) -> String {
    e.to_string()
}

impl Chargen {
    /// The main menu up, the rules' tables loaded; `seed` is the CRT rand's for the class
    /// selection's portraits.
    pub fn new(w: &mut MemWorld<ResHost>, seed: u32) -> Result<Chargen, String> {
        let mut c = Chargen::bare(w, seed)?;
        c.main_menu(w).map_err(stop_string)?;
        Ok(c)
    }

    /// The state with no screen up.
    fn bare(w: &mut MemWorld<ResHost>, seed: u32) -> Result<Chargen, String> {
        let tables = Tables::load(|name| w.host.res.read(name, "2da").ok().flatten())?;
        Ok(Chargen {
            tables,
            rand: Rand(seed),
            chars: Vec::new(),
            character: None,
            screens: Vec::new(),
            mode: Mode::QuickOrCustom,
            step: 0,
            portraits: Vec::new(),
            portrait_at: 0,
            point_buy: None,
            ability_row: 0,
            skills_entry: Vec::new(),
            skill_row: 0,
            feats: None,
            feat_flow: flow::FlowList::default(),
            name: Vec::new(),
            class_hover: None,
            bic: None,
            quit: false,
            said: Vec::new(),
            rules: None,
            views_on: std::env::var("TSL_CHARGEN_VIEWS").map_or(true, |v| v != "0"),
            grow: [-1.0; 6],
            confirm: None,
            skill_info: None,
            levelup: None,
            portrait_timer: 0.0,
            cg: Default::default(),
            cancel_allowed: true,
            tutorials: Vec::new(),
            repeats: Vec::new(),
            cleaned: Vec::new(),
        })
    }

    fn say(&mut self, line: String) {
        println!("newgame: {line}");
        self.said.push(line);
    }

    /// A message box (CSWGuiMessageBox) with the talk table's `strref`, OK only; its text
    /// printed too.
    fn message(&mut self, w: &mut MemWorld<ResHost>, strref: u32) {
        let text = w.host.talk(strref);
        self.say(format!("message {strref:#x}: {}", String::from_utf8_lossy(&text)));
        if let Err(e) = self.message_box(w, &text, None) {
            eprintln!("newgame: message box: {e}");
        }
    }

    /// A message box with OK and Cancel; OK runs `then`.
    fn ask(&mut self, w: &mut MemWorld<ResHost>, strref: u32, then: Confirm) -> Res<()> {
        let text = w.host.talk(strref);
        self.say(format!("message {strref:#x}: {}", String::from_utf8_lossy(&text)));
        self.message_box(w, &text, Some(then))
    }

    /// The feats popup (the in-game GUI's CSWGuiSkillInfoBox, skillinfo_p: LBL_MESSAGE
    /// with the title, LB_SKILLS with a CSWGuiInGameSkillEntry for each feat, 0xa512
    /// for the gained feats, 0xa510 for the recommended): printed, not drawn (tsl-gui has no
    /// CSWGuiInGameSkillEntry).
    fn feat_popup(&mut self, w: &mut MemWorld<ResHost>, title: u32, feats: &[u16]) {
        let mut text = String::from_utf8_lossy(&w.host.talk(title)).into_owned();
        for &f in feats {
            text.push_str(" | ");
            text.push_str(&String::from_utf8_lossy(&self.feat_name(w, f)));
        }
        self.say(format!("message {title:#x}: {text}"));
        // (kind 1): the feat's Icon and name; "inone" and no name for an id the table lacks.
        let rows: Vec<crate::gui_skillinfo::Row> = feats
            .iter()
            .map(|&f| match self.tables.feat(f) {
                Some(ft) => {
                    let icon = &ft.icon[..ft.icon.iter().position(|&b| b == 0).unwrap_or(16)];
                    crate::gui_skillinfo::Row { icon: String::from_utf8_lossy(icon).to_ascii_lowercase(), strref: ft.name as u32 }
                }
                None => crate::gui_skillinfo::Row::none(),
            })
            .collect();
        if let Err(e) = self.skill_info(w, title, &rows) {
            eprintln!("newgame: feats pop-up: {e}");
        }
    }

    /// The pop-up drawn (gui_skillinfo.rs): modal, added as a message box is.
    fn skill_info(&mut self, w: &mut MemWorld<ResHost>, title: u32, rows: &[crate::gui_skillinfo::Row]) -> Res<()> {
        self.remove(w, Kind::SkillInfo)?;
        let mut info = crate::gui_skillinfo::SkillInfo::new(w)?;
        info.show(w, title, rows)?;
        let s = Screen { kind: Kind::SkillInfo, panel: info.p.panel, controls: info.p.controls.clone(), extra: Vec::new() };
        self.skill_info = Some(info);
        self.add(w, s, 1)
    }

    /// Its OK.
    fn skill_info_done(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.skill_info = None;
        self.remove(w, Kind::SkillInfo)?;
        // The level up's feats popup closed: its callback shows the automatic powers.
        if let Some(p) = self.levelup.as_mut().map(|l| std::mem::take(&mut l.then_powers)) {
            self.powers_popup(w, &p);
        }
        Ok(())
    }

    /// The panels drawn, back to front.
    pub fn panels(&self) -> Vec<u32> {
        self.screens.iter().map(|s| s.panel).collect()
    }

    /// Every control up, for naming what the mouse is over.
    pub fn controls(&self) -> Controls {
        self.screens.iter().flat_map(|s| s.controls.iter().cloned()).collect()
    }

    pub fn screen(&self, kind: Kind) -> Option<&Screen> {
        self.screens.iter().find(|s| s.kind == kind)
    }

    fn index(&self, kind: Kind) -> Option<usize> {
        self.screens.iter().position(|s| s.kind == kind)
    }

    fn add(&mut self, w: &mut MemWorld<ResHost>, s: Screen, flags: u32) -> Res<()> {
        let m = w.manager;
        w.tcall(F_ADD_PANEL, m, &[s.panel, flags, 1])?;
        w.reset_scratch();
        let kind = s.kind;
        self.screens.push(s);
        // AddPanel's OnPanelAdded for the screens whose lists are standalone (gui_chargen_events.rs).
        self.on_added(w, kind)
    }

    /// The panel off the manager (the game pops it off the modal stack and marks it for
    /// removal; CSWGuiManager::Update then removes it).
    fn remove(&mut self, w: &mut MemWorld<ResHost>, kind: Kind) -> Res<()> {
        if let Some(i) = self.index(kind) {
            let s = self.screens.remove(i);
            let m = w.manager;
            w.tcall(F_REMOVE_PANEL, m, &[s.panel])?;
            w.reset_scratch();
        }
        Ok(())
    }

    /// The view's creature: the character file the character makes, loaded as the server loads
    /// it (git::load_player_character), so the view shows what the game will.
    fn creature_of(&mut self, w: &mut MemWorld<ResHost>, c: &Character) -> Option<tsl_world::Creature> {
        use tsl_world::gff::Reader;
        let bic = c.bic(&self.tables);
        let f = tsl_world::gff::File::new(&bic)?;
        let top = f.top_level().unwrap_or(0);
        let rules = self.rules.get_or_insert_with(|| tsl_render::area::world_rules(&w.host.res));
        let (creature, _) = tsl_world::git::load_player_character(&f, top, &mut tsl_world::ObjectIds::default(), &w.host.res.resman, &tsl_world::NoTalk, rules)?;
        Some(creature)
    }

    /// A 3D view (CSWGui3DSceneView) drawn: `c` in `view`'s scene at the size of the screen's
    /// label `tag`, the picture as the label's fill.
    fn show_view(&mut self, w: &mut MemWorld<ResHost>, kind: Kind, tag: &str, c: &Character, view: crate::gui_scene::View) -> Res<()> {
        if !self.views_on {
            return Ok(());
        }
        let Some(label) = self.screen(kind).and_then(|s| s.get(tag)) else { return Ok(()) };
        let e = w.rext(label + control::EXTENT)?;
        if e.width <= 0 || e.height <= 0 {
            return Ok(());
        }
        let Some(creature) = self.creature_of(w, c) else { return Ok(()) };
        let Some(panel) = self.screen(kind).map(|s| s.panel) else { return Ok(()) };
        // Drawn every frame from now on (gui_scene.rs `Live`: CSWGui3DSceneView::Draw animates its scene).
        match crate::gui_scene::show_creature(w, panel, label, &creature, &view, crate::gui_scene::Dressing::World) {
            Some((name, calls, line)) => {
                if !calls.is_empty() {
                    self.say(format!("view {tag}: {}", crate::gui_scene::setup_line(&calls)));
                }
                self.say(format!("view {tag}: {line}"));
                if let Some(s) = self.screen(kind) {
                    Edit { w }.fill(s, tag, name.as_bytes())?;
                }
            }
            None if w.host.live.off => self.views_on = false,
            None => {}
        }
        Ok(())
    }

    fn character(&self) -> &Character {
        self.character.as_ref().expect("a character after the class selection")
    }

    // --- The main menu ---------------------------------------------------------------------------

    fn main_menu(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let s = load(w, Kind::MainMenu, "mainmenu8x6_p", (1, 1), &tags(&MAIN_MENU))?;
        let mut e = Edit { w };
        for tag in MAIN_MENU_HIDDEN {
            e.visible(&s, tag, false)?;
        }
        self.add(w, s, 2)?;
        // CSWGuiMainMenu's constructor tail: the last game's folders emptied, the pause popped (the menu the
        // class selection's Back brings is a new one: the main loop's DisplayMainMenu makes it).
        self.apply(w, Kind::MainMenu, tsl_render::main_menu_events::constructor_tail())
    }

    // --- The class selection -------------------------------------------------------------------

    fn class_selection(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.remove(w, Kind::MainMenu)?;
        self.chars = Character::class_selection(&self.tables, &mut self.rand);
        let mut list = Vec::new();
        for i in 1..=6 {
            list.push(format!("BTN_SEL{i}"));
            list.push(format!("3D_MODEL{i}"));
        }
        list.extend(tags(&["LBL_INSTRUCTION", "LBL_CHAR_GEN", "LBL_DESC", "LBL_CLASS", "BTN_BACK"]));
        let s = load(w, Kind::ClassSel, "ClassSel_p", (1, 1), &list)?;
        let mut e = Edit { w };
        for i in 1..=6 {
            e.pulse_highlight(&s, &format!("BTN_SEL{i}"))?;
        }
        e.no_highlight(&s, "BTN_BACK")?;
        e.active(&s, "BTN_SEL1")?;
        self.add(w, s, 2)?;
        self.class_highlight(w, 0)?;
        for i in 0..self.chars.len() {
            let c = self.chars[i].clone();
            self.show_view(w, Kind::ClassSel, &format!("3D_MODEL{}", i + 1), &c, crate::gui_scene::class_selection())?;
        }
        for (i, c) in self.chars.iter().enumerate() {
            let s = &c.stats;
            println!("newgame: slot {} class {} gender {} portrait {} ({}) appearance {}", i + 1, s.class(0), s.gender, s.portrait_id, String::from_utf8_lossy(&s.portrait[..s.portrait.iter().position(|&b| b == 0).unwrap_or(16)]), s.appearance);
        }
        Ok(())
    }

    fn class_highlight(&mut self, w: &mut MemWorld<ResHost>, i: usize) -> Res<()> {
        if self.class_hover == Some(i) {
            return Ok(());
        }
        self.class_hover = Some(i);
        let Some(s) = self.screen(Kind::ClassSel) else { return Ok(()) };
        let Some(button) = s.get(&format!("BTN_SEL{}", i + 1)) else { return Ok(()) };
        w.w32(button + control::LAST_EVENT, 0)?;
        w.w32(button + control::LAST_EVENT_ARG, 1)?;
        let mut members = vec![(0x1188, Class::Label.size(), "LBL_DESC".to_string()), (0x12d0, Class::Label.size(), "LBL_CLASS".to_string())];
        for k in 0..6u32 {
            members.push((tsl_render::chargen_panels::SLOT0 + k * tsl_render::chargen_panels::SLOT_SIZE, Class::Button.size(), format!("BTN_SEL{}", k + 1)));
        }
        let mut h = lift::LiftHost::new(w, s.panel, &members, |tag| s.get(tag)).with_slots();
        let control = lift::BASE + tsl_render::chargen_panels::SLOT0 + i as u32 * tsl_render::chargen_panels::SLOT_SIZE;
        tsl_render::chargen_panels::class_highlight(&mut h, lift::BASE, control);
        let failed = h.failed.take();
        if let Some(e) = failed {
            self.say(format!("class highlight: {e}"));
        }
        Ok(())
    }

    fn choose_class(&mut self, w: &mut MemWorld<ResHost>, i: usize) -> Res<()> {
        let c = self.chars[i].clone();
        self.say(format!("class selection: slot {} (class {}, gender {})", i + 1, c.stats.class(0), c.stats.gender));
        self.character = Some(c);
        self.main_panel(w)
    }

    /// : back to the main menu.
    fn class_back(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.remove(w, Kind::ClassSel)?;
        self.class_hover = None;
        self.main_menu(w)
    }

    // --- The main panel ---------------------------------------------------------------------------

    fn main_panel(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let s = load(w, Kind::MainCg, "MAINCG_p", (1, 1), &tags(&MAINCG))?;
        self.add(w, s, 3)?;
        self.mode = Mode::QuickOrCustom;
        self.name.clear();
        self.show_name(w)?;
        self.show_portrait(w)?;
        // virtual method: the quick or custom panel, AddPanel(1, 1).
        self.apply(w, Kind::MainCg, tsl_render::chargen_events::main_panel_added(0))
    }

    /// + : LBL_NAME the name, LBL_CLASS the class's name and a space
    /// (GetClassesString up to its " (").
    fn show_name(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let class = self.character().stats.class(0);
        let strref = self.tables.class(class).map_or(-1, |c| c.name);
        let class_name = [w.host.talk(strref as u32), b" ".to_vec()].concat();
        let name = self.name.clone();
        let Some(s) = self.screen(Kind::MainCg) else { return Ok(()) };
        let mut e = Edit { w };
        e.text(s, "LBL_NAME", &name)?;
        e.text(s, "LBL_CLASS", &class_name)?;
        Ok(())
    }

    /// portrait: PORTRAIT_LBL filled with the character's portrait, its text
    /// emptied.
    fn show_portrait(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let p = self.character().stats.portrait;
        let name = p[..p.iter().position(|&b| b == 0).unwrap_or(16)].to_vec();
        let Some(s) = self.screen(Kind::MainCg) else { return Ok(()) };
        let mut e = Edit { w };
        e.fill(s, "PORTRAIT_LBL", &name)?;
        e.text(s, "PORTRAIT_LBL", b"")?;
        // model: the creature again in the record view.
        let c = self.character().clone();
        let good_evil = c.stats.good_evil as i16;
        // The creature remade (CSWCCreature's constructor: elapsed 0, the first fidget a minute or more away).
        self.cg = crate::gui_scene::CgState::constructed(self.rand.rand());
        self.show_view(w, Kind::MainCg, "MODEL_LBL", &c, crate::gui_scene::record(good_evil))
    }

    fn show_stats(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let t = &self.tables;
        let Some(c) = self.character.as_mut() else { return Ok(()) };
        let s = &mut c.stats;
        s.set_fort(t);
        s.set_will(t);
        s.set_reflex(t);
        let mut ac = (chargen::modifier(s.abilities[1]) as i32 + s.dex_bonus as i32) as i8 as i32 + 10;
        let mut hit_die = 0u8;
        for i in 0..s.class_count {
            if let Some(row) = t.class(s.class(i)) {
                let level = s.class_level(i) as usize;
                ac += row.armor_class.as_ref().map_or(0, |a| if (1..=60).contains(&level) { a.get(level).copied().unwrap_or(0) as i8 as i32 } else { 0 });
                hit_die = row.hit_die;
            }
        }
        s.armor_class = ac as i16;
        let vitality = hit_die as i32 + s.hit_points as i32 + chargen::modifier(s.abilities[2]) as i32;
        let values = [
            ("STR_AB_LBL", s.base[0] as i32),
            ("DEX_AB_LBL", s.base[1] as i32),
            ("CON_AB_LBL", s.base[2] as i32),
            ("INT_AB_LBL", s.base[3] as i32),
            ("WIS_AB_LBL", s.base[4] as i32),
            ("CHA_AB_LBL", s.base[5] as i32),
            ("LBL_VIT", vitality),
            ("LBL_DEF", s.armor_class as i32),
            ("NEW_FORT_LBL", s.fort as i32),
            ("NEW_REFL_LBL", s.reflex as i32),
            ("NEW_WILL_LBL", s.will as i32),
        ];
        let Some(screen) = self.screens.iter().find(|x| x.kind == Kind::MainCg || x.kind == Kind::LevelUpMain) else { return Ok(()) };
        let mut e = Edit { w };
        for (tag, v) in values {
            e.text(screen, tag, v.to_string().as_bytes())?;
        }
        Ok(())
    }

    /// : the six ability labels and the five others emptied, the stats reset
    fn clear_stats(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let t = &self.tables;
        if let Some(c) = self.character.as_mut() {
            c.reset(t);
        }
        let Some(s) = self.screen(Kind::MainCg) else { return Ok(()) };
        let mut e = Edit { w };
        for tag in ["STR_AB_LBL", "DEX_AB_LBL", "CON_AB_LBL", "INT_AB_LBL", "WIS_AB_LBL", "CHA_AB_LBL", "LBL_VIT", "LBL_DEF", "NEW_FORT_LBL", "NEW_REFL_LBL", "NEW_WILL_LBL"] {
            e.text(s, tag, b"")?;
        }
        Ok(())
    }

    // --- Quick or custom -----------------------------------------------------------------------

    fn quick_or_custom(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let mut s = load(w, Kind::QuickOrCustom, "QORCPNL_p", (0, 1), &tags(&["QUICK_CHAR_BTN", "CUST_CHAR_BTN", "LB_DESC", "LBL_RANALOG", "BTN_BACK"]))?;
        let mut e = Edit { w };
        e.description_item(&mut s, "LB_DESC", "LB_DESC item")?;
        e.pulse_highlight(&s, "QUICK_CHAR_BTN")?;
        e.pulse_highlight(&s, "CUST_CHAR_BTN")?;
        e.no_highlight(&s, "BTN_BACK")?;
        e.active(&s, "QUICK_CHAR_BTN")?;
        self.add(w, s, 1)?;
        self.qorc_describe(w, 0xf1)?;
        self.mode = Mode::QuickOrCustom;
        Ok(())
    }

    /// : the main panel's sub panel changed.
    fn switch(&mut self, w: &mut MemWorld<ResHost>, to: Mode) -> Res<()> {
        if to == self.mode && self.screens.iter().any(|s| matches!(s.kind, Kind::QuickOrCustom | Kind::Quick | Kind::Custom)) {
            return Ok(());
        }
        for k in [Kind::QuickOrCustom, Kind::Quick, Kind::Custom] {
            self.remove(w, k)?;
        }
        self.step = 0;
        match to {
            Mode::QuickOrCustom => self.quick_or_custom(w)?,
            Mode::Quick => self.quick_panel(w)?,
            Mode::Custom => self.custom_panel(w)?,
        }
        self.mode = to;
        Ok(())
    }

    /// : the sub panels and the main panel gone: back to the class selection.
    fn main_back(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        for k in [Kind::QuickOrCustom, Kind::Quick, Kind::Custom, Kind::MainCg] {
            self.remove(w, k)?;
        }
        self.character = None;
        Ok(())
    }

    // --- The quick and custom panels ---------------------------------------------------------------

    fn step_panel(&mut self, w: &mut MemWorld<ResHost>, kind: Kind, gui: &str, steps: usize) -> Res<Screen> {
        let mut list = Vec::new();
        for i in 1..=steps {
            list.push(format!("LBL_{i}"));
            list.push(format!("BTN_STEPNAME{i}"));
            list.push(format!("LBL_NUM{i}"));
        }
        if kind == Kind::Custom {
            list.extend(tags(&["BTN_BACK", "BTN_CANCEL"]));
        } else {
            list.extend(tags(&["BTN_CANCEL", "BTN_BACK"]));
        }
        let s = load(w, kind, gui, (0, 1), &list)?;
        let mut e = Edit { w };
        for i in 1..=steps {
            if let Some(c) = s.get(&format!("LBL_{i}")) {
                e.w.tcall(F_BORDER_SET_PULSING, c + tsl_gui::obj::label::BORDER + tsl_gui::obj::border::PARAMS, &[1, 0, 1])?;
                // CSWGuiCustomPanel's constructor: each LBL_n's border and
                // highlight border flags take 2 in their two low bits; the quick panel's leaves them.
                if kind == Kind::Custom {
                    for border in [tsl_gui::obj::label::BORDER, tsl_gui::obj::label::HILIGHT] {
                        let at = c + border + tsl_gui::obj::border::FLAGS;
                        let f = e.w.r32(at)?;
                        e.w.w32(at, (f & 0xffff_fffc) | 2)?;
                    }
                }
            }
        }
        e.no_highlight(&s, "BTN_BACK")?;
        e.no_highlight(&s, "BTN_CANCEL")?;
        Ok(s)
    }

    fn quick_panel(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let s = self.step_panel(w, Kind::Quick, "QUICKPNL_p", 3)?;
        self.add(w, s, 1)?;
        self.mode = Mode::Quick;
        self.show_steps(w, 0)?;
        self.apply(w, Kind::Quick, tsl_render::chargen_events::quick_added())?;
        let s = &self.character().stats;
        self.say(format!("quick character: STR..CHA {:?}, skills {:?}, feats {:?}", s.base, s.skill_ranks, s.feats));
        Ok(())
    }

    fn custom_panel(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let s = self.step_panel(w, Kind::Custom, "CUSTPNL_p", 6)?;
        self.add(w, s, 1)?;
        self.mode = Mode::Custom;
        self.show_steps(w, 0)
    }

    fn show_steps(&mut self, w: &mut MemWorld<ResHost>, step: usize) -> Res<()> {
        self.step = step;
        let (kind, panel, layout) = if self.mode == Mode::Custom {
            (Kind::Custom, lift::Panel::Custom, &tsl_render::chargen_panels::CUSTOM)
        } else {
            (Kind::Quick, lift::Panel::Quick, &tsl_render::chargen_panels::QUICK)
        };
        let Some(s) = self.screen(kind) else { return Ok(()) };
        let members = lift::members_of(panel);
        let mut h = lift::LiftHost::new(w, s.panel, &members, |tag| s.get(tag));
        tsl_render::chargen_panels::steps(&mut h, lift::BASE, layout, step as i32);
        let failed = h.failed.take();
        if let Some(e) = failed {
            self.say(format!("step list: {e}"));
        }
        Ok(())
    }

    fn qorc_describe(&mut self, w: &mut MemWorld<ResHost>, strref: u32) -> Res<()> {
        let Some(s) = self.screen(Kind::QuickOrCustom) else { return Ok(()) };
        let members = lift::members_of(lift::Panel::QuickOrCustom);
        let item = s.get("LB_DESC item");
        let mut h = lift::LiftHost::new(w, s.panel, &members, |tag| s.get(tag)).with_member(0x410, tsl_gui::snapshot::Class::Label.size(), item);
        tsl_render::chargen_panels::qorc_describe(&mut h, lift::BASE, strref);
        let failed = h.failed.take();
        if let Some(e) = failed {
            self.say(format!("quick or custom description: {e}"));
        }
        Ok(())
    }

    /// A step button clicked: the screen it opens (only the current step's is enabled).
    fn step_clicked(&mut self, w: &mut MemWorld<ResHost>, n: usize) -> Res<()> {
        if n != self.step {
            return Ok(());
        }
        let custom = self.mode == Mode::Custom;
        match (custom, n) {
            (_, 0) => self.portrait_screen(w),
            (true, 1) => self.abilities_screen(w),
            (true, 2) => self.skills_screen(w),
            (true, 3) => self.feats_screen(w),
            (true, 4) | (false, 1) => self.name_screen(w),
            (true, 5) | (false, 2) => self.play(w),
            _ => Ok(()),
        }
    }

    fn step_done(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if self.levelup.is_some() {
            return self.lu_step_done(w);
        }
        let next = self.step + 1;
        self.show_steps(w, next)
    }

    /// The panel's back: at the first step back to quick or custom with the
    /// character reset; later one step back, undoing the step's
    /// stats as the custom panel does.
    fn panel_back(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if self.step == 0 {
            self.clear_stats(w)?;
            return self.switch(w, Mode::QuickOrCustom);
        }
        let step = self.step - 1;
        self.show_steps(w, step)?;
        if self.mode == Mode::Custom {
            match step {
                1 => self.clear_stats(w)?,
                2 | 3 => {
                    if let Some(c) = self.character.as_mut() {
                        c.stats.clear_feats();
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// BTN_CANCEL: at the first step as back; later the game asks
    /// (0x1ad27) and, answered yes, goes back to quick or custom.
    fn panel_cancel(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if self.step != 0 {
            return self.ask(w, 0x1ad27, Confirm::PanelCancel);
        }
        self.step = 0;
        self.clear_stats(w)?;
        self.switch(w, Mode::QuickOrCustom)
    }

    // --- Portrait ---------------------------------------------------------------------------------

    fn portrait_screen(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let list = tags(&[
            "MAIN_TITLE_LBL",
            "SUB_TITLE_LBL",
            "LBL_PORTRAIT",
            "LBL_HEAD",
            "LBL_BEVEL_L",
            "LBL_BEVEL_M",
            "LBL_BEVEL_R",
            "LBL_BEVEL_T",
            "LBL_BEVEL_B",
            "BTN_BACK",
            "BTN_ACCEPT",
            "BTN_ARRL",
            "BTN_ARRR",
            "LBL_BAR1",
            "LBL_BAR2",
            "LBL_BAR3",
            "LBL_BAR4",
            "LBL_BAR5",
            "LBL_BAR6",
            "LBL_BAR7",
            "LBL_BAR8",
        ]);
        let s = load(w, Kind::Portrait, "PORTCUST_p", (1, 1), &list)?;
        let mut e = Edit { w };
        for tag in ["BTN_BACK", "BTN_ACCEPT", "BTN_ARRL", "BTN_ARRR"] {
            e.no_highlight(&s, tag)?;
        }
        self.portrait_pose(w);
        self.add(w, s, 3)?;
        // : the list, the place of the character's portrait in it.
        let st = &self.character().stats;
        let (gender, class, current) = (st.gender, st.class(0), st.portrait_id);
        self.portraits = chargen::portraits(&self.tables, gender, class);
        self.portrait_at = self.portraits.iter().position(|p| p.row == current).unwrap_or(0);
        self.show_portrait_choice(w)
    }

    /// : LBL_PORTRAIT the portrait at the place.
    fn show_portrait_choice(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(p) = self.portraits.get(self.portrait_at).copied() else { return Ok(()) };
        let name = self.tables.portrait_resref(p.row);
        let Some(s) = self.screen(Kind::Portrait) else { return Ok(()) };
        let mut e = Edit { w };
        e.fill(s, "LBL_PORTRAIT", &name)?;
        // The view: the character with this portrait's appearance (with flags 2 makes
        // the head again; the body stays), the hook by the gender byte (0 'm', any other 'f').
        let mut c = self.character().clone();
        c.set_portrait(&self.tables, p);
        let female = c.stats.gender != 0;
        self.say(format!("portrait view: {} of {}: row {} ({}), appearance {}, gender {}", self.portrait_at + 1, self.portraits.len(), p.row, String::from_utf8_lossy(&name), p.appearance, c.stats.gender));
        self.show_view(w, Kind::Portrait, "LBL_HEAD", &c, crate::gui_scene::head(female))
    }

    fn portrait_step(&mut self, w: &mut MemWorld<ResHost>, by: i32) -> Res<()> {
        let n = self.portraits.len() as i32;
        if n == 0 {
            return Ok(());
        }
        let mut at = self.portrait_at as i32 + by;
        if at < 0 {
            at = n - 1;
        }
        if at >= n {
            at = 0;
        }
        self.portrait_at = at as usize;
        self.show_portrait_choice(w)
    }

    /// : the portrait and its appearance into the character, the screen gone, the
    /// step done.
    fn portrait_accept(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(p) = self.portraits.get(self.portrait_at).copied() else { return Ok(()) };
        let t = &self.tables;
        if let Some(c) = self.character.as_mut() {
            c.set_portrait(t, p);
        }
        self.say(format!("portrait {} (appearance {})", p.row, p.appearance));
        self.remove(w, Kind::Portrait)?;
        self.show_portrait(w)?;
        self.step_done(w)
    }

    /// : back without a change.
    fn portrait_back(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.remove(w, Kind::Portrait)
    }

    // --- Attributes -------------------------------------------------------------------------------

    fn abilities_screen(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let mut list = tags(&[
            "MAIN_TITLE_LBL",
            "SUB_TITLE_LBL",
            "REMAINING_BOX_LBL",
            "REMAINING_SELECTIONS_LBL",
            "SELECTIONS_REMAINING_LBL",
            "COST_LBL",
            "COST_POINTS_LBL",
            "LB_DESC",
            "BTN_ACCEPT",
            "BTN_RECOMMENDED",
            "BTN_BACK",
        ]);
        for row in ABILITY_ROWS {
            for t in ["POINTS_BTN", "LBL", "MINUS_BTN", "PLUS_BTN"] {
                list.push(format!("{row}_{t}"));
            }
            list.push(format!("LBL_BONUS_{row}"));
        }
        list.extend(tags(&["LBL_BAR1", "LBL_BAR2", "LBL_BAR3", "LBL_BAR4", "LBL_PORTRAIT"]));
        let mut s = load(w, Kind::Abilities, "ABCHRGEN_p", (1, 1), &list)?;
        let mut e = Edit { w };
        e.description_item(&mut s, "LB_DESC", "LB_DESC item")?;
        for tag in ["BTN_ACCEPT", "BTN_RECOMMENDED", "BTN_BACK"] {
            e.no_highlight(&s, tag)?;
        }
        self.add(w, s, 3)?;
        self.point_buy = Some(PointBuy::new(&self.character().stats));
        self.ability_row = 0;
        self.show_abilities(w)?;
        // The portrait's fill (the constructor's SetFillImage on LBL_PORTRAIT).
        let p = self.character().stats.portrait;
        let name = p[..p.iter().position(|&b| b == 0).unwrap_or(16)].to_vec();
        if let Some(s) = self.screen(Kind::Abilities) {
            Edit { w }.fill(s, "LBL_PORTRAIT", &name)?;
        }
        Ok(())
    }

    /// The rows (the value, the modifier, the buttons shown where a step is possible), the points
    /// and the selected row.
    fn show_abilities(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(p) = self.point_buy.clone() else { return Ok(()) };
        let row = self.ability_row;
        let Some(s) = self.screen(Kind::Abilities) else { return Ok(()) };
        let description = w.host.talk(ABILITY_DESCRIPTIONS[row]);
        let mut e = Edit { w };
        e.text(s, "REMAINING_SELECTIONS_LBL", p.points.to_string().as_bytes())?;
        for (i, name) in ABILITY_ROWS.iter().enumerate() {
            let v = p.values[i];
            e.text(s, &format!("{name}_POINTS_BTN"), v.to_string().as_bytes())?;
            e.text(s, &format!("LBL_BONUS_{name}"), chargen::modifier_text(v).as_bytes())?;
            e.visible(s, &format!("{name}_MINUS_BTN"), v != 8)?;
            e.visible(s, &format!("{name}_PLUS_BTN"), v != 18)?;
            let colour = if i == row { LIGHT } else { GREEN };
            e.color(s, &format!("{name}_POINTS_BTN"), colour)?;
            e.color(s, &format!("{name}_LBL"), colour)?;
        }
        e.text(s, "COST_POINTS_LBL", PointBuy::cost(p.values[row]).to_string().as_bytes())?;
        e.description(s, "LB_DESC", "LB_DESC item", &description)?;
        Ok(())
    }

    fn ability_step(&mut self, w: &mut MemWorld<ResHost>, row: usize, up: bool) -> Res<()> {
        self.ability_row = row;
        let Some(p) = self.point_buy.as_mut() else { return Ok(()) };
        let r = if up { p.raise(row) } else { p.lower(row) };
        if let Err(refused) = r {
            self.message(w, refused.strref());
        }
        self.show_abilities(w)
    }

    /// : OK, refused with points left; else (the values into the
    /// stats), the screen gone, the main panel's stats, the step done.
    fn abilities_accept(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(p) = self.point_buy.clone() else { return Ok(()) };
        let t = &self.tables;
        let r = match self.character.as_mut() {
            Some(c) => p.apply(t, &mut c.stats),
            None => return Ok(()),
        };
        if let Err(refused) = r {
            self.message(w, refused.strref());
            return Ok(());
        }
        self.say(format!("attributes {:?}", self.character().stats.base));
        self.remove(w, Kind::Abilities)?;
        self.show_stats(w)?;
        self.step_done(w)
    }

    /// (in the chargen): the class's recommendations, no points left.
    fn abilities_recommended(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let t = &self.tables;
        let s = self.character.as_ref().map(|c| c.stats.clone());
        if let (Some(p), Some(s)) = (self.point_buy.as_mut(), s) {
            p.recommended(t, &s);
        }
        self.show_abilities(w)
    }

    /// : back; the points pool 30 again.
    fn abilities_back(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if let Some(c) = self.character.as_mut() {
            c.stats.ability_points = 30;
        }
        self.remove(w, Kind::Abilities)
    }

    // --- Skills -----------------------------------------------------------------------------------

    fn skills_screen(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let mut list = tags(&[
            "MAIN_TITLE_LBL",
            "SUB_TITLE_LBL",
            "REMAINING_BOX_LBL",
            "REMAINING_SELECTIONS_LBL",
            "SELECTIONS_REMAINING_LBL",
            "COST_LBL",
            "COST_POINTS_LBL",
            "CLASSSKL_LBL",
            "LB_DESC",
            "BTN_ACCEPT",
            "BTN_RECOMMENDED",
            "BTN_BACK",
            "LBL_BAR1",
            "LBL_BAR2",
        ]);
        // The constructor's order: COMPUTER_USE, DEMOLITIONS, STEALTH, PERSUADE, REPAIR,
        // SECURITY, AWARENESS, TREAT_INJURY (the members are by skill).
        for k in [0, 1, 2, 4, 5, 6, 3, 7] {
            let (row, short) = SKILL_ROWS[k];
            list.push(format!("{row}_POINTS_BTN"));
            list.push(format!("{row}_LBL"));
            list.push(format!("{short}_MINUS_BTN"));
            list.push(format!("{short}_PLUS_BTN"));
        }
        let mut s = load(w, Kind::Skills, "SKCHRGEN_p", (1, 1), &list)?;
        let mut e = Edit { w };
        if self.levelup.is_some() {
            e.strref(&s, "MAIN_TITLE_LBL", 0x42f)?;
        }
        e.description_item(&mut s, "LB_DESC", "LB_DESC item")?;
        for tag in ["BTN_ACCEPT", "BTN_RECOMMENDED", "BTN_BACK"] {
            e.no_highlight(&s, tag)?;
        }
        self.add(w, s, 3)?;
        // The constructor (chargen): each skill's rank cleared, the colours by cost, the skill
        // points (AddSkillPointsPerLevel).
        let t = &self.tables;
        let level_up = self.levelup.is_some();
        if let Some(c) = self.character.as_mut() {
            // The level up keeps the ranks.
            if !level_up {
                for k in 0..8u16 {
                    c.stats.set_skill_rank(t, k, 0);
                    if let Some(v) = c.stats.skill_totals.get_mut(k as usize) {
                        *v = 0;
                    }
                }
            }
            c.stats.add_skill_points_per_level(t);
        }
        self.skills_entry = self.character().stats.skill_ranks.clone();
        let points = self.character().stats.skill_points;
        if let Some(lu) = self.levelup.as_mut() {
            lu.skill_points = points;
        }
        self.skill_row = 0;
        if let Some(s) = self.screen(Kind::Skills) {
            let mut e = Edit { w };
            for (k, (row, _)) in SKILL_ROWS.iter().enumerate() {
                let cost = self.character().stats.skill_cost(&self.tables, k as u16, true);
                let colour = if cost == 1 { ORANGE } else { GREEN };
                e.default_color(s, &format!("{row}_POINTS_BTN"), colour)?;
                e.default_color(s, &format!("{row}_LBL"), colour)?;
            }
        }
        self.show_skills(w)
    }

    /// The rows (rank, the buttons shown where a step is possible), the points and the selected
    /// row.
    fn show_skills(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let t = &self.tables;
        let Some(c) = &self.character else { return Ok(()) };
        let st = &c.stats;
        let row = self.skill_row;
        let description = t.skills.get(row).map(|k| w.host.talk(k.description as u32)).unwrap_or_default();
        let Some(s) = self.screens.iter().find(|x| x.kind == Kind::Skills) else { return Ok(()) };
        let mut e = Edit { w };
        e.text(s, "REMAINING_SELECTIONS_LBL", st.skill_points.to_string().as_bytes())?;
        for (k, (name, short)) in SKILL_ROWS.iter().enumerate() {
            let rank = st.skill_rank(k as u16);
            e.text(s, &format!("{name}_POINTS_BTN"), rank.to_string().as_bytes())?;
            e.visible(s, &format!("{short}_MINUS_BTN"), rank != self.skills_entry.get(k).copied().unwrap_or(0))?;
            e.visible(s, &format!("{short}_PLUS_BTN"), rank != st.max_rank(t, k as u16))?;
            let cost = st.skill_cost(t, k as u16, true);
            let colour = if k == row { if cost == 1 { ORANGE } else { LIGHT } } else if cost == 1 { ORANGE } else { GREEN };
            e.color(s, &format!("{name}_POINTS_BTN"), colour)?;
            e.color(s, &format!("{name}_LBL"), colour)?;
            e.pulse(s, &format!("{name}_POINTS_BTN"), k == row)?;
            e.pulse(s, &format!("{name}_LBL"), k == row)?;
        }
        let class_skill = st.is_class_skill(t, row as u16);
        e.strref(s, "CLASSSKL_LBL", if class_skill { 0x9508 } else { 0x9509 })?;
        e.color(s, "CLASSSKL_LBL", if class_skill { ORANGE } else { GREEN })?;
        e.text(s, "COST_POINTS_LBL", st.skill_cost(t, row as u16, true).to_string().as_bytes())?;
        e.description(s, "LB_DESC", "LB_DESC item", &description)?;
        Ok(())
    }

    fn skill_step(&mut self, w: &mut MemWorld<ResHost>, k: usize, up: bool) -> Res<()> {
        self.skill_row = k;
        let t = &self.tables;
        let floor = self.skills_entry.get(k).copied().unwrap_or(0);
        if let Some(c) = self.character.as_mut() {
            if up {
                let st = &c.stats;
                let cost = st.skill_cost(t, k as u16, true);
                if cost == 0 || cost > st.skill_points as i32 || st.skill_rank(k as u16) >= st.max_rank(t, k as u16) {
                    // The game's message (0xa5e6 and friends) for a rank it won't give.
                    println!("newgame: skill {k} can't go higher");
                } else {
                    c.stats.raise_skill(t, k as u16);
                }
            } else {
                c.stats.lower_skill(t, k as u16, floor);
            }
        }
        self.show_skills(w)
    }

    fn skills_recommended(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let t = &self.tables;
        let entry = self.skills_entry.clone();
        let level_up = self.levelup.as_ref().map(|l| l.skill_points);
        if let Some(c) = self.character.as_mut() {
            match level_up {
                // The level up: the entry points back.
                Some(points) => c.stats.skill_points = points,
                None => {
                    c.stats.skill_points = 0;
                    c.stats.add_skill_points_per_level(t);
                    c.stats.clear_skills();
                    c.stats.update_skill_totals(t);
                }
            }
            for (k, r) in entry.iter().enumerate() {
                c.stats.set_skill_rank(t, k as u16, *r);
            }
            let class = c.stats.class(c.stats.class_count - 1);
            // second argument: every skill for the player, the
            // NPC-usable ones for a party member (by its tag).
            let all = level_up.is_none() || c.stats.tag.is_empty();
            c.stats.recommended_skills(t, class, all);
            c.stats.update_skill_totals(t);
        }
        self.show_skills(w)
    }

    /// : OK (with points left the game asks first, 0xa357); the screen gone, the
    /// step done.
    fn skills_accept(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if self.character().stats.skill_points > 0 {
            return self.ask(w, 0xa357, Confirm::SkillsAccept);
        }
        self.skills_done(w)
    }

    /// : the skills kept, the screen gone, the step done.
    fn skills_done(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let t = &self.tables;
        if let Some(c) = self.character.as_mut() {
            c.stats.update_skill_totals(t);
        }
        self.say(format!("skills {:?} ({} left)", self.character().stats.skill_ranks, self.character().stats.skill_points));
        self.remove(w, Kind::Skills)?;
        self.step_done(w)
    }

    /// : back; the ranks and points cleared.
    fn skills_back(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if self.levelup.is_some() {
            self.remove(w, Kind::Skills)?;
            return self.lu_step_back(w);
        }
        let t = &self.tables;
        if let Some(c) = self.character.as_mut() {
            for k in 0..8u16 {
                c.stats.set_skill_rank(t, k, 0);
                if let Some(v) = c.stats.skill_totals.get_mut(k as usize) {
                    *v = 0;
                }
            }
            c.stats.skill_points = 0;
        }
        self.remove(w, Kind::Skills)
    }

    // --- Feats --------------------------------------------------------------------------------------

    fn feats_screen(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.feats_panel(w, false)
    }

    fn feats_panel(&mut self, w: &mut MemWorld<ResHost>, bonus: bool) -> Res<()> {
        let t = &self.tables;
        let Some(c) = self.character.as_mut() else { return Ok(()) };
        let picker = chargen::FeatPicker::new_for(t, &mut c.stats, bonus, self.levelup.is_some());
        self.say(format!("feats ({}): granted {:?}, {} to pick from {} available", if bonus { "bonus" } else { "regular" }, picker.granted, picker.left, picker.available.len()));
        if picker.left == 0 {
            self.feats = Some(picker);
            return self.feats_accept(w);
        }
        let list = tags(&[
            "MAIN_TITLE_LBL",
            "SUB_TITLE_LBL",
            "REMAINING_BOX_LBL",
            "STD_REMAINING_SELECTIONS_LBL",
            "STD_SELECTIONS_REMAINING_LBL",
            "LB_DESC",
            "LB_FEATS",
            "LBL_NAME",
            "BTN_ACCEPT",
            "BTN_RECOMMENDED",
            "BTN_BACK",
            "BTN_SELECT",
            "LBL_BAR1",
            "LBL_BAR2",
        ]);
        let mut s = load(w, Kind::Feats, "FTCHRGEN_p", (1, 1), &list)?;
        // The constructor: LB_FEATS's dispatch table, CSWGuiListBox::SetSelectOnLeftClick with 1, after
        // its AddEvent 0x1f8 and 0x1f9: a press selects the row under the mouse, the mouse over a row selects nothing.
        if let Some(lb) = s.get("LB_FEATS") {
            w.vcall(lb, V_SELECT_ON_LEFT_CLICK, &[1])?;
        }
        let mut e = Edit { w };
        if self.levelup.is_some() {
            e.strref(&s, "MAIN_TITLE_LBL", 0x42f)?;
        }
        e.description_item(&mut s, "LB_DESC", "LB_DESC item")?;
        if bonus {
            e.strref(&s, "SUB_TITLE_LBL", 0x524)?;
        }
        for tag in ["BTN_ACCEPT", "BTN_RECOMMENDED", "BTN_BACK", "BTN_SELECT"] {
            e.no_highlight(&s, tag)?;
        }
        // The chart's rows, their
        // row items LB_FEATS's items.
        let ids: Vec<[u32; 3]> = picker.chart.iter().map(|r| r.map(|f| if f == 0xffff { tsl_render::flow_chart::NO_FEAT } else { u32::from(f) })).collect();
        let tables = &self.tables;
        let icon = |id: u32| tables.feat(id as u16).map(|f| f.icon[..f.icon.iter().position(|&b| b == 0).unwrap_or(16)].to_ascii_lowercase()).unwrap_or_default();
        let chart = flow::FlowList::new(w, s.get("LB_FEATS"), &ids, &icon)?;
        for (i, it) in chart.items.iter().enumerate() {
            s.extra.push((format!("feat row {i}"), *it));
        }
        self.feat_flow = chart;
        self.add(w, s, 3)?;
        let granted = picker.granted.clone();
        self.feats = Some(picker);
        self.show_feats(w)?;
        let flags = u32::from(self.levelup.is_some()) | (u32::from(!granted.is_empty()) << 2);
        self.popups(w, false, flags, &granted)?;
        Ok(())
    }

    pub(super) fn popups(&mut self, w: &mut MemWorld<ResHost>, powers: bool, flags: u32, ids: &[u16]) -> Res<()> {
        use tsl_render::flow_screens::{self as screens, fun};
        let mut chart = flow::FlowList::default();
        let flag_at = if powers { 0x1bb4 } else { 0x1be0 };
        let then = {
            let mut h = flow::Handlers::new(w, 0, &mut chart, 0, 0);
            h.words.push((flag_at, flags));
            screens::popup_added(&mut h, powers);
            h.then
        };
        for (function, args) in then {
            match function {
                fun::CLIENT_TUTORIAL => {
                    self.say(format!("tutorial {:#x} asked for: no tutorial box over these screens, none shown", args[0]));
                    self.tutorials.push(args[0]);
                }
                fun::FEATS_POPUP => {
                    let then = {
                        let mut h = flow::Handlers::new(w, 0, &mut chart, 0, 0);
                        h.words.push((0x1be0, flags));
                        screens::feats_popup(&mut h);
                        h.then
                    };
                    for (f, a) in then {
                        match f {
                            fun::SET_PAUSED_BY_COMBAT => self.say(format!(": SetPausedByCombat({}, {}, {}) outside a level up: the new game runs no world to pause", a[0], a[1], a[2])),
                            fun::ADD_PANEL => self.feat_popup(w, 0xa512, ids),
                            _ => {}
                        }
                    }
                }
                fun::POWERS_POPUP => {
                    let powers: Vec<i32> = ids.iter().map(|&p| i32::from(p as i16)).collect();
                    self.powers_popup(w, &powers);
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// BTN_SELECT as the screens' show and draw functions set it (flow_screens.rs `power_shown`, `select_drawn`, over the
    /// state byte at `b.mode`): its text (the screen's add or remove text, by the member the call names), its text's
    /// colour (the global's), its border's colour, the
    /// pad glyph.
    pub(super) fn select_button(&mut self, w: &mut MemWorld<ResHost>, kind: Kind, tag: &str, b: tsl_render::flow_screens::SelectButton, texts: (&[u8], &[u8]), run: &dyn Fn(&mut flow::Handlers)) -> Res<()> {
        use tsl_render::flow_screens::fun;
        let mut chart = flow::FlowList::default();
        let (then, words) = {
            let mut h = flow::Handlers::new(w, 0, &mut chart, 0, 0);
            run(&mut h);
            (std::mem::take(&mut h.then), std::mem::take(&mut h.words))
        };
        let Some(s) = self.screen(kind) else { return Ok(()) };
        let Some(button) = s.get(tag) else { return Ok(()) };
        let mut e = Edit { w };
        for (function, args) in &then {
            match *function {
                fun::SET_TEXT => {
                    let member = args[0].wrapping_sub(flow::SCREEN_TOKEN);
                    e.text(s, tag, if member == b.add { texts.0 } else { texts.1 })?;
                }
                fun::SET_COLOR => {
                    if let Some(rgb) = tsl_render::gui_colours::by_global(args[0]) {
                        e.color(s, tag, rgb)?;
                    }
                }
                _ => {}
            }
        }
        for k in 0..3u32 {
            if let Some(&(_, v)) = words.iter().find(|x| x.0 == b.colour + 4 * k) {
                e.w.w32(button + 0x98 + 4 * k, v)?;
            }
        }
        if then.iter().any(|t| t.0 == fun::ADD_GLYPH) {
            self.say(format!("{tag}: the pad glyph 0x78: not drawn here"));
        }
        Ok(())
    }

    /// The feat a name and description belong to.
    fn feat_name(&self, w: &mut MemWorld<ResHost>, feat: u16) -> Vec<u8> {
        self.tables.feat(feat).map(|f| w.host.talk(f.name as u32)).unwrap_or_default()
    }

    fn show_feats(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(mut p) = self.feats.clone() else { return Ok(()) };
        let chart = &mut self.feat_flow.chart;
        chart.set_states(3);
        for (list, state) in [(&p.had, 1u8), (&p.picks, 4), (&p.available, 0), (&p.granted, 2)] {
            for &f in list {
                chart.set_feat_state(u32::from(f), state);
            }
        }
        if p.selected == 0xffff {
            p.selected = chart.first() as u16;
        }
        chart.select(u32::from(p.selected));
        let row = chart.row as usize;
        let item = self.feat_flow.items.get(row).copied();
        self.feats = Some(p);
        if let (Some(lb), Some(item)) = (self.screen(Kind::Feats).and_then(|s| s.get("LB_FEATS")), item) {
            w.tcall(F_LB_SELECT_CONTROL, lb, &[item, 0])?;
            w.reset_scratch();
        }
        self.show_feat(w)
    }

    /// : the shown feat's name in LBL_NAME (coloured by its state), BTN_SELECT "Add Feat" or "Remove Feat"
    /// its description, the picks left.
    fn show_feat(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(p) = self.feats.clone() else { return Ok(()) };
        let feat = p.selected;
        let name = self.feat_name(w, feat);
        let description = self.tables.feat(feat).map(|f| w.host.talk(f.description as u32)).unwrap_or_default();
        let add = [w.host.talk(0x9637), b" ".to_vec(), w.host.talk(0xa5f7)].concat();
        let remove = [w.host.talk(0x9638), b" ".to_vec(), w.host.talk(0xa5f7)].concat();
        let Some(s) = self.screen(Kind::Feats) else { return Ok(()) };
        let mut e = Edit { w };
        let state = p.state(feat);
        use chargen::FeatState::*;
        let (button, colour) = match state {
            Available => (&add, GREEN),
            Picked => (&remove, GREEN),
            Granted | Had => (&remove, DARK),
            Unavailable => (&add, DARK),
        };
        e.text(s, "BTN_SELECT", button)?;
        e.color(s, "BTN_SELECT", colour)?;
        e.text(s, "LBL_NAME", &name)?;
        e.text(s, "STD_REMAINING_SELECTIONS_LBL", p.left.to_string().as_bytes())?;
        e.description(s, "LB_DESC", "LB_DESC item", &description)?;
        // virtual method (flow_screens.rs `select_drawn`, run before each Draw: the state byte holds what
        // answered for the shown feat: available 0, picked 1, granted 2, had 3, the rest 4): BTN_SELECT greyed
        // for 2, 3 ("Remove Feat", the glyph) and 4 ("Add Feat").
        let mode = match state {
            Available => 0,
            Picked => 1,
            Granted => 2,
            Had => 3,
            Unavailable => 4,
        };
        let b = tsl_render::flow_screens::FEATS_SELECT;
        self.select_button(w, Kind::Feats, "BTN_SELECT", b, (&add, &remove), &|h| {
            h.words.push((b.mode, mode));
            tsl_render::flow_screens::select_drawn(h, false, 1f32.to_bits());
        })?;
        Ok(())
    }

    pub fn overlay_for(&self, w: &mut MemWorld<ResHost>, panel: u32) -> Vec<tsl_gui::mem::Draw> {
        let mut out = self.power_overlay(w, panel);
        if self.screen(Kind::Feats).is_some_and(|s| s.panel == panel) {
            out.extend(self.feats_overlay(w));
        }
        out
    }

    /// The panel is drawn this frame (bit 6, DetermineNeedToDraw's; CSWGuiPanel::Draw draws nothing without it).
    pub(super) fn panel_drawn(w: &mut MemWorld<ResHost>, panel: u32) -> bool {
        w.r32(panel + tsl_gui::obj::panel::FLAGS).is_ok_and(|f| f & tsl_gui::obj::panel::DRAWN != 0)
    }

    /// The chart's cells from its blocks (gui_flow.rs `FlowList::draw`: CSWGuiSkillFlow::Draw over each row the list
    /// shows), while the feats panel is drawn.
    fn feats_overlay(&self, w: &mut MemWorld<ResHost>) -> Vec<tsl_gui::mem::Draw> {
        let Some(s) = self.screen(Kind::Feats) else { return Vec::new() };
        if !Self::panel_drawn(w, s.panel) {
            return Vec::new();
        }
        let Some(lb) = s.get("LB_FEATS") else { return Vec::new() };
        self.feat_flow.draw(w, lb)
    }

    /// Chart row `r` as CSWGuiSkillFlow's block holds it for (flow_chart.rs `FlowItem::feat_at`): the
    /// row's feats (-1 for none) and its cells' extents as SetExtent lays them out from the place
    /// OrganizeControls gave the row in the list's item area; with the row's own extent (left, top and the flow's
    /// width and height, which SetExtent keeps whatever width the list hands it). None without the row or its item.
    fn flow_row(&self, w: &mut MemWorld<ResHost>, r: usize) -> Option<(tsl_render::flow_chart::FlowItem, tsl_gui::rect::Extent)> {
        let mut f = self.feat_flow.clone();
        f.lay_out(w);
        let e = f.row_extent(w, r)?;
        Some((f.chart.rows.get(r)?.clone(), e))
    }
}

impl Chargen {
    /// - (0x1f8): the cell holding the point in the row now selected becomes the chart's selection
    /// and is shown.
    ///
    /// So a click selects a cell and a double click on it takes the feat or gives it back. The release does nothing
    /// to the chart: the list's 0x27 has no handler on this screen, and neither have the highlight's events 0 and 1.
    /// The row selected before the press is the chart's selected row: every change of the chart's selection
    /// selects that row in the list, and with
    /// select-on-left-click the mouse over a row selects nothing.
    pub fn pressed(&mut self, w: &mut MemWorld<ResHost>, c: u32) -> Res<()> {
        // The level up's powers chart is the same list of CSWGuiSkillFlow rows with the same two events (gui_levelup.rs).
        if self.front() == Some(Kind::Powers) {
            return self.lu_powers_pressed(w, c);
        }
        if self.front() != Some(Kind::Feats) {
            return Ok(());
        }
        let Some(lb) = self.screen(Kind::Feats).and_then(|s| s.get("LB_FEATS")) else { return Ok(()) };
        if c != lb {
            return Ok(());
        }
        // HandleLMouseDown's own test: an enabled list, a hit on a row (not the scroll bar).
        if (w.r32(lb + control::FLAGS)? >> 3) & 1 == 0 {
            self.say("feats: press on LB_FEATS: the list is disabled, no chart event".to_string());
            return Ok(());
        }
        let at = w.scratch(4)?;
        let hit = w.tcall(tsl_gui::funcs::controls::F_LISTBOX_HIT_LOCAL, lb, &[at])?;
        let index = w.ri32(at)?;
        w.reset_scratch();
        let (x, y) = (w.ri32(lb + tsl_gui::obj::listbox::LOCAL_X)?, w.ri32(lb + tsl_gui::obj::listbox::LOCAL_Y)?);
        let double = w.r32(w.manager + tsl_gui::obj::manager::FLAGS)? & 1 != 0;
        if hit == 0 || index < 0 {
            let on = if index < 0 && hit != 0 { "its scroll bar" } else { "no row" };
            self.say(format!("feats: press on LB_FEATS at ({x}, {y}) of its item area, on {on}: no chart event"));
            return Ok(());
        }
        let r = index as usize;
        let Some((row, row_e)) = self.flow_row(w, r) else {
            self.say(format!("feats: press on LB_FEATS row {r} at ({x}, {y}): no chart row {r}"));
            return Ok(());
        };
        // the game's row is the flow control, as wide as its own extent (HitCheckMouse, both ends
        // inclusive); this list's row items are as wide as the list. Outside the flow the game's list hits no row.
        if !row_e.contains_inclusive(x, y) {
            self.say(format!("feats: press on LB_FEATS at ({x}, {y}), right of row {r}'s flow ({}, {}, {} x {}): no row, no chart event", row_e.left, row_e.top, row_e.width, row_e.height));
            // The list selected the row item the press was on; the game's list selected nothing: back to the chart's row.
            return self.show_feats(w);
        }
        self.say(format!("feats: press on LB_FEATS row {r} at ({x}, {y}), double click {double}"));
        let _ = row;
        use tsl_render::flow_screens::{self as screens, fun};
        if double {
            // 0x1f9 runs before the press selects the row: GetSelectedControl answers the row selected before
            // the chart's selected row (every change of the chart's selection selects its row in the list).
            let before = self.feat_flow.items.get(self.feat_flow.chart.row as usize).copied();
            let selected = self.feat_flow.chart.selected();
            let then = {
                let mut h = flow::Handlers::new(w, screens::FEATS.chart, &mut self.feat_flow, lb, screens::FEATS.list);
                h.selected_item = before;
                screens::double_clicked(&mut h, screens::FEATS, fun::FEATS_TOGGLE);
                h.then
            };
            match then.iter().find(|t| t.0 == fun::FEATS_TOGGLE) {
                Some((_, a)) => {
                    let feat = a[0] as u16;
                    self.say(format!("feats: 0x1f9: the cell at the point in the row selected before holds feat {feat}, the chart's selected feat: taken or given back"));
                    self.feat_toggle_of(w, feat)?;
                }
                None => self.say(format!("feats: 0x1f9: the cell at the point in the row selected before is not the chart's selected feat ({selected:#x}): nothing")),
            }
        }
        let then = {
            let mut h = flow::Handlers::new(w, screens::FEATS.chart, &mut self.feat_flow, lb, screens::FEATS.list);
            screens::pressed(&mut h, screens::FEATS, fun::FEATS_SHOW);
            h.then
        };
        for (function, args) in then {
            if function != fun::FEATS_SHOW {
                continue;
            }
            let feat = args[0] as u16;
            let name = self.feat_name(w, feat);
            let state = self.feats.as_ref().map(|p| p.state(feat));
            self.say(format!("feats: 0x1f8: row {r}'s cell at the point holds feat {feat} ({}, {state:?}): selected and shown", String::from_utf8_lossy(&name)));
            if let Some(p) = self.feats.as_mut() {
                p.selected = feat;
            }
            self.show_feat(w)?;
        }
        Ok(())
    }

    /// The feats screen's picker while it is up (the selected feat, the picks, the picks left), for the tests.
    #[cfg(test)]
    pub fn feat_picker(&self) -> Option<&chargen::FeatPicker> {
        self.feats.as_ref()
    }

    /// Where the mouse goes to press cell `col` of chart row `row` (from 0): the middle of the cell as `overlay` draws
    /// it, in the window's GUI pixels (the panel's place, the list's item area, the row's place in it). An error when
    /// the feats screen is not up, the cell is empty or the row is scrolled out of the list.
    pub fn feat_cell_point(&self, w: &mut MemWorld<ResHost>, row: usize, col: usize) -> Result<(i32, i32), String> {
        let stop = |e: tsl_gui::world::Stop| e.to_string();
        // The level up's powers chart when its screen is up (the same rows: gui_levelup.rs).
        if let (Some(p), Some(s)) = (self.levelup.as_ref().and_then(|l| l.powers.as_ref()), self.screen(Kind::Powers)) {
            let ids = p.chart.get(row).ok_or_else(|| format!("the chart has {} rows", p.chart.len()))?;
            if col > 2 || ids[col] < 0 {
                return Err(format!("row {} has no power in column {}", row + 1, col + 1));
            }
            let lb = s.get("LB_POWERS").ok_or("no LB_POWERS")?;
            return p.flow.clone().cell_point(w, s.panel, lb, row, col);
        }
        let (Some(p), Some(s)) = (&self.feats, self.screen(Kind::Feats)) else { return Err("the feats screen isn't up".into()) };
        let feats = p.chart.get(row).ok_or_else(|| format!("the chart has {} rows", p.chart.len()))?;
        if col > 2 || feats[col] == 0xffff {
            return Err(format!("row {} has no feat in column {}", row + 1, col + 1));
        }
        let lb = s.get("LB_FEATS").ok_or("no LB_FEATS")?;
        let _ = stop;
        self.feat_flow.clone().cell_point(w, s.panel, lb, row, col)
    }

    fn feat_toggle(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(feat) = self.feats.as_ref().map(|p| p.selected) else { return Ok(()) };
        self.feat_toggle_of(w, feat)
    }

    /// : the feat taken or given back, or the box that refuses it; then (`show_feats`).
    fn feat_toggle_of(&mut self, w: &mut MemWorld<ResHost>, feat: u16) -> Res<()> {
        let names: HashMap<u16, Vec<u8>> = self.tables.feats.defined.iter().map(|&f| (f, self.feat_name(w, f))).collect();
        let name = |f: u16| names.get(&f).cloned().unwrap_or_default();
        let t = &self.tables;
        let (Some(p), Some(c)) = (self.feats.as_mut(), self.character.as_ref()) else { return Ok(()) };
        if let Err(strref) = p.toggle(t, &c.stats, feat, &name) {
            self.message(w, strref);
        } else {
            let p = self.feats.as_ref().expect("the picker");
            self.say(format!("feat {feat}: {:?}, picks {:?}", p.state(feat), p.picks));
        }
        self.show_feats(w)
    }

    /// BTN_RECOMMENDED: the class's recommended picks (the game lists them
    /// 0xa510).
    fn feats_recommended(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let names: HashMap<u16, Vec<u8>> = self.tables.feats.defined.iter().map(|&f| (f, self.feat_name(w, f))).collect();
        let name = |f: u16| names.get(&f).cloned().unwrap_or_default();
        let t = &self.tables;
        let (Some(p), Some(c)) = (self.feats.as_mut(), self.character.as_ref()) else { return Ok(()) };
        let rec = p.recommended(t, &c.stats, &name);
        if let Some(&f) = rec.first() {
            p.selected = f;
        }
        self.say(format!("recommended feats {rec:?}"));
        self.feat_popup(w, 0xa510, &rec);
        self.show_feats(w)
    }

    /// : OK; the picks into the character; the bonus feats' panel next if the level
    /// gives bonus feats, else the step done.
    fn feats_accept(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(p) = self.feats.clone() else { return Ok(()) };
        let r = match self.character.as_mut() {
            Some(c) => p.accept(&mut c.stats),
            None => return Ok(()),
        };
        match r {
            Err(strref) => {
                self.message(w, strref);
                Ok(())
            }
            Ok(bonus_next) => {
                self.say(format!("feats {:?}", self.character().stats.feats));
                self.remove(w, Kind::Feats)?;
                self.feats = None;
                self.feat_flow = flow::FlowList::default();
                if bonus_next {
                    return self.feats_panel(w, true);
                }
                self.step_done(w)
            }
        }
    }

    /// : back; the feats cleared.
    fn feats_back(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if self.levelup.is_some() {
            self.feats = None;
            self.feat_flow = flow::FlowList::default();
            self.remove(w, Kind::Feats)?;
            return self.lu_step_back(w);
        }
        if let Some(c) = self.character.as_mut() {
            c.stats.clear_feats();
        }
        self.feats = None;
        self.feat_flow = flow::FlowList::default();
        self.remove(w, Kind::Feats)
    }

    // --- Name --------------------------------------------------------------------------------------

    fn name_screen(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let s = load(w, Kind::Name, "NAME_p", (1, 1), &tags(&["END_BTN", "MAIN_TITLE_LBL", "SUB_TITLE_LBL", "BTN_RANDOM", "BTN_BACK", "NAME_BOX_EDIT"]))?;
        let mut e = Edit { w };
        e.no_highlight(&s, "END_BTN")?;
        // The edit text's limit: 18 characters.
        if let Some(c) = s.get("NAME_BOX_EDIT") {
            w.w16(c + tsl_gui::obj::editbox::TEXT + tsl_gui::obj::edit_text::MAX_CHARS, 0x12)?;
        }
        self.add(w, s, 1)?;
        // virtual method: the name so far, else a random one.
        if self.name.is_empty() {
            self.random_name(w)?;
        } else {
            self.show_edit(w)?;
        }
        Ok(())
    }

    fn show_edit(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let name = self.name.clone();
        let Some(s) = self.screen(Kind::Name) else { return Ok(()) };
        let Some(c) = s.get("NAME_BOX_EDIT") else { return Ok(()) };
        let at = w.scratch(8)?;
        w.exo_init(at, &name)?;
        w.tcall(F_EDIT_SET_VALUE, c + tsl_gui::obj::editbox::TEXT, &[at])?;
        w.reset_scratch();
        Ok(())
    }

    /// : CSWNameGen::GetRandomName(6, 6, 15) for a woman, (6, 5, 15) for a man:
    /// a first name from humanf.ltr or humanm.ltr and a last name from humanl.ltr (chargen.rs
    /// `random_full_name`), NameFilter.2da's names drawn again.
    fn random_name(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let female = self.character().stats.gender == 1;
        let table = |w: &mut MemWorld<ResHost>, name: &str| w.host.res.read(name, "ltr").ok().flatten().and_then(|d| chargen::Ltr::parse(&d));
        let first = table(w, if female { "humanf" } else { "humanm" });
        let last = table(w, "humanl");
        let filter: Vec<Vec<u8>> = w
            .host
            .res
            .read("namefilter", "2da")
            .ok()
            .flatten()
            .and_then(|d| tsl_world::c2da::C2da::load(&d).ok())
            .map(|t| (0..t.rows()).filter_map(|r| { let (v, found) = t.string_entry(r, b"Name"); found.then(|| v.to_ascii_lowercase()) }).collect())
            .unwrap_or_default();
        let filtered = |name: &[u8]| filter.iter().any(|f| *f == name.to_ascii_lowercase());
        self.name = match (first, last) {
            (Some(f), Some(l)) => chargen::random_full_name(&f, &l, 15, &mut self.rand, &filtered),
            _ => Vec::new(),
        };
        self.say(format!("random name {}", String::from_utf8_lossy(&self.name)));
        self.show_edit(w)
    }

    /// Characters typed into the edit box (CSWGuiEditText::AddNewChar / RemoveLastChar).
    pub fn typed(&mut self, w: &mut MemWorld<ResHost>, text: &str) -> Res<()> {
        let Some(s) = self.screen(Kind::Name) else { return Ok(()) };
        let Some(c) = s.get("NAME_BOX_EDIT") else { return Ok(()) };
        let edit = c + tsl_gui::obj::editbox::TEXT;
        for ch in text.chars() {
            match ch {
                '\u{8}' => {
                    w.tcall(F_EDIT_REMOVE_LAST, edit, &[])?;
                    self.name.pop();
                }
                c if ((' '..='~').contains(&c) || ('\u{a0}'..='\u{ff}').contains(&c)) && self.name.len() < 18 => {
                    // AddNewChar takes the character as a C string (Windows-1252 / Latin-1 single byte).
                    let at = w.scratch(2)?;
                    w.write(at, &[c as u8, 0])?;
                    w.tcall(F_EDIT_ADD_CHAR, edit, &[at])?;
                    self.name.push(c as u8);
                }
                _ => {}
            }
            w.reset_scratch();
        }
        Ok(())
    }

    /// : an empty (or whitespace-only) name is refused (0xa578); else it is the character's, the main
    /// panel shows it, the step is done.
    fn name_accept(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let mut trimmed = self.name.clone();
        while trimmed.last().is_some_and(|b| b.is_ascii_whitespace()) {
            trimmed.pop();
        }
        let lead = trimmed.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(trimmed.len());
        trimmed.drain(..lead);
        let ok = (!trimmed.is_empty()).then(|| self.character.as_mut().and_then(|c| c.set_name(&trimmed))).flatten();
        if ok.is_none() {
            self.message(w, 0xa578);
            return Ok(());
        }
        self.name = self.character().stats.first_name.clone();
        self.say(format!("name {}", String::from_utf8_lossy(&self.name)));
        self.remove(w, Kind::Name)?;
        self.show_name(w)?;
        self.step_done(w)
    }

    fn name_back(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.remove(w, Kind::Name)
    }

    // --- Play ---------------------------------------------------------------------------------------

    fn play(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let t = &self.tables;
        let Some(c) = self.character.as_mut() else { return Ok(()) };
        c.stats.force_points = 0;
        let bic = c.bic(t);
        self.say(format!("play: the character file ({} bytes), Module.Load {}", bic.len(), crate::newgame::FIRST_MODULE));
        self.bic = Some(bic);
        self.main_back(w)
    }

    // --- Input -----------------------------------------------------------------------------------

    /// The mouse's highlight moved to `c` (the framework's event 0 on the control): the class
    /// selection's description, quick or custom's, a row of the attributes or skills.
    pub fn hovered(&mut self, w: &mut MemWorld<ResHost>, c: Option<u32>) -> Res<()> {
        let Some(c) = c else { return Ok(()) };
        let Some((kind, tag)) = self.screens.iter().rev().find_map(|s| s.tag_of(c).map(|t| (s.kind, t.to_string()))) else { return Ok(()) };
        match kind {
            Kind::MainMenu if tag.starts_with("BTN_") => {
                let mut h = lift::LiftHost::new(w, 0, &[], |_| None);
                tsl_render::chargen_panels::main_menu_highlight(&mut h, c);
            }
            Kind::ClassSel => {
                if let Some(n) = tag.strip_prefix("BTN_SEL").and_then(|n| n.parse::<usize>().ok()) {
                    self.class_highlight(w, n - 1)?;
                }
            }
            Kind::QuickOrCustom => {
                let strref = match tag.as_str() {
                    "QUICK_CHAR_BTN" => 0xf1,
                    "CUST_CHAR_BTN" => 0xf2,
                    _ => return Ok(()),
                };
                self.qorc_describe(w, strref)?;
            }
            Kind::Abilities => {
                if let Some(i) = ABILITY_ROWS.iter().position(|r| tag.starts_with(r) && tag.ends_with("_POINTS_BTN")) {
                    self.ability_row = i;
                    if self.levelup.is_some() {
                        self.lu_abilities_press(w, &tag)?;
                    } else {
                        self.show_abilities(w)?;
                    }
                }
            }
            Kind::Skills => {
                if let Some(k) = SKILL_ROWS.iter().position(|(r, _)| tag == format!("{r}_POINTS_BTN")) {
                    self.skill_row = k;
                    self.show_skills(w)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The left button released over `c` (the framework's event 0x27 on it): the handler the
    /// screen's constructor gave it. Disabled controls fire nothing.
    pub fn clicked(&mut self, w: &mut MemWorld<ResHost>, c: u32) -> Res<()> {
        if w.r32(c + control::FLAGS)? & control::ENABLED == 0 {
            return Ok(());
        }
        let Some((kind, tag)) = self.screens.iter().rev().find_map(|s| s.tag_of(c).map(|t| (s.kind, t.to_string()))) else { return Ok(()) };
        self.press(w, kind, &tag)
    }

    /// A control's handler by screen and tag (what a click or the drive's `click=TAG` runs).
    pub fn press(&mut self, w: &mut MemWorld<ResHost>, kind: Kind, tag: &str) -> Res<()> {
        let t = tag;
        match kind {
            Kind::MainMenu => match t {
                "BTN_NEWGAME" => self.class_selection(w)?,
                "BTN_EXIT" => self.quit = true,
                _ => {}
            },
            Kind::ClassSel => {
                if let Some(n) = t.strip_prefix("BTN_SEL").and_then(|n| n.parse::<usize>().ok()) {
                    self.class_highlight(w, n - 1)?;
                    self.choose_class(w, n - 1)?;
                } else if t == "BTN_BACK" {
                    self.class_back(w)?;
                }
            }
            Kind::QuickOrCustom => match t {
                "QUICK_CHAR_BTN" => self.switch(w, Mode::Quick)?,
                "CUST_CHAR_BTN" => self.switch(w, Mode::Custom)?,
                "BTN_BACK" => self.main_back(w)?,
                _ => {}
            },
            Kind::Quick | Kind::Custom => {
                if let Some(n) = t.strip_prefix("BTN_STEPNAME").and_then(|n| n.parse::<usize>().ok()) {
                    self.step_clicked(w, n - 1)?;
                } else if t == "BTN_BACK" {
                    self.panel_back(w)?;
                } else if t == "BTN_CANCEL" {
                    self.panel_cancel(w)?;
                }
            }
            Kind::Portrait => match t {
                "BTN_ARRL" => self.portrait_step(w, -1)?,
                "BTN_ARRR" => self.portrait_step(w, 1)?,
                "BTN_ACCEPT" => self.portrait_accept(w)?,
                "BTN_BACK" => self.portrait_back(w)?,
                _ => {}
            },
            Kind::Abilities if self.levelup.is_some() => self.lu_abilities_press(w, t)?,
            Kind::LevelUpPanel | Kind::Powers => self.lu_press(w, kind, t)?,
            Kind::Abilities => {
                if let Some(i) = ABILITY_ROWS.iter().position(|r| t == format!("{r}_PLUS_BTN")) {
                    self.ability_step(w, i, true)?;
                } else if let Some(i) = ABILITY_ROWS.iter().position(|r| t == format!("{r}_MINUS_BTN")) {
                    self.ability_step(w, i, false)?;
                } else if let Some(i) = ABILITY_ROWS.iter().position(|r| t == format!("{r}_POINTS_BTN")) {
                    self.ability_row = i;
                    self.show_abilities(w)?;
                } else {
                    match t {
                        "BTN_ACCEPT" => self.abilities_accept(w)?,
                        "BTN_RECOMMENDED" => self.abilities_recommended(w)?,
                        "BTN_BACK" => self.abilities_back(w)?,
                        _ => {}
                    }
                }
            }
            Kind::Skills => {
                if let Some(k) = SKILL_ROWS.iter().position(|(_, s)| t == format!("{s}_PLUS_BTN")) {
                    self.skill_step(w, k, true)?;
                } else if let Some(k) = SKILL_ROWS.iter().position(|(_, s)| t == format!("{s}_MINUS_BTN")) {
                    self.skill_step(w, k, false)?;
                } else if let Some(k) = SKILL_ROWS.iter().position(|(r, _)| t == format!("{r}_POINTS_BTN")) {
                    self.skill_row = k;
                    self.show_skills(w)?;
                } else {
                    match t {
                        "BTN_ACCEPT" => self.skills_accept(w)?,
                        "BTN_RECOMMENDED" => self.skills_recommended(w)?,
                        "BTN_BACK" => self.skills_back(w)?,
                        _ => {}
                    }
                }
            }
            Kind::Feats => match t {
                "BTN_SELECT" => self.feat_toggle(w)?,
                "BTN_ACCEPT" => self.feats_accept(w)?,
                "BTN_RECOMMENDED" => self.feats_recommended(w)?,
                "BTN_BACK" => self.feats_back(w)?,
                _ => {}
            },
            Kind::Name => match t {
                "END_BTN" => self.name_accept(w)?,
                "BTN_RANDOM" => self.random_name(w)?,
                "BTN_BACK" => self.name_back(w)?,
                _ => {}
            },
            Kind::Message => match t {
                "BTN_OK" => self.message_done(w, true)?,
                "BTN_CANCEL" => self.message_done(w, false)?,
                _ => {}
            },
            Kind::SkillInfo => {
                if t == "BTN_OK" {
                    self.skill_info_done(w)?;
                }
            }
            Kind::MainCg | Kind::LevelUpMain => {}
        }
        Ok(())
    }

    /// A click by tag on the front-most screen that has it (the drive's `click=TAG`).
    pub fn press_tag(&mut self, w: &mut MemWorld<ResHost>, tag: &str) -> Result<(), String> {
        // The level up's powers list by row (`click=power N`, from 1).
        if let Some(n) = tag.strip_prefix("power ")
            && self.front() == Some(Kind::Powers)
        {
            let (row, tier) = n.trim().split_once('.').unwrap_or((n.trim(), "1"));
            let (row, tier) = (row.parse::<usize>().map_err(|e| e.to_string())?, tier.parse::<usize>().map_err(|e| e.to_string())?);
            return self.lu_select_power(w, row.saturating_sub(1), tier.saturating_sub(1)).map_err(stop_string);
        }
        // A message box up is modal: only its buttons.
        let modal_kind = self.front().filter(|k| matches!(k, Kind::Message | Kind::SkillInfo));
        let found = self.screens.iter().rev().filter(|s| modal_kind.is_none_or(|k| s.kind == k)).find(|s| s.get(tag).is_some()).map(|s| (s.kind, s.get(tag)));
        match found {
            Some((kind, Some(c))) => {
                let enabled = w.r32(c + control::FLAGS).map_err(stop_string)? & control::ENABLED != 0;
                if !enabled {
                    return Err(format!("{tag} is disabled"));
                }
                self.press(w, kind, tag).map_err(stop_string)
            }
            _ => Err(format!("no {tag} on the screens up ({:?})", self.screens.iter().map(|s| s.kind).collect::<Vec<_>>())),
        }
    }

    /// The highlight by tag (the drive's `hover=TAG`).
    pub fn hover_tag(&mut self, w: &mut MemWorld<ResHost>, tag: &str) -> Result<(), String> {
        let c = self.screens.iter().rev().find_map(|s| s.get(tag)).ok_or_else(|| format!("no {tag} up"))?;
        self.hovered(w, Some(c)).map_err(stop_string)
    }

    /// The front screen's panel (the one the manager's modal stack has on top).
    pub fn front(&self) -> Option<Kind> {
        self.screens.last().map(|s| s.kind)
    }

}

impl Chargen {
    /// CSWGuiClassSelection::virtual method, before the panel's Draw: each class button
    /// grows while it is highlighted (its top toward 157 of the 600-line layout, scaled by the
    /// GUI's height) and shrinks back otherwise (toward 167), over a quarter second for the
    /// full 10 lines, the button
    /// and its 3D view moved by the same amount on every side (`class_frame`: the standalone flow's body).
    pub fn frame(&mut self, w: &mut MemWorld<ResHost>, dt: f32) -> Res<()> {
        self.main_panel_frame(w, dt)?;
        self.class_frame(w, dt)
    }

    fn class_frame(&mut self, w: &mut MemWorld<ResHost>, dt: f32) -> Res<()> {
        use tsl_render::chargen_panels::{SLOT_SIZE, SLOT0, class_frame};
        use tsl_net::client::world_host::WorldHost;
        let Some(s) = self.screen(Kind::ClassSel) else { return Ok(()) };
        let mut members = Vec::new();
        for k in 0..6u32 {
            members.push((SLOT0 + k * SLOT_SIZE, Class::Button.size(), format!("BTN_SEL{}", k + 1)));
            members.push((SLOT0 + k * SLOT_SIZE + 0x1d0, Class::Control.size(), format!("3D_MODEL{}", k + 1)));
        }
        let timer = |k: usize| lift::BASE + SLOT0 + k as u32 * SLOT_SIZE + 0x268;
        let mut h = lift::LiftHost::new(w, s.panel, &members, |tag| s.get(tag));
        for (k, t) in self.grow.iter().enumerate() {
            h.write(timer(k), t.to_bits());
        }
        class_frame(&mut h, lift::BASE, dt.to_bits());
        for k in 0..6 {
            self.grow[k] = f32::from_bits(h.read(timer(k)));
        }
        let failed = h.failed.take();
        if let Some(e) = failed {
            self.say(format!("class selection frame: {e}"));
        }
        Ok(())
    }
}

impl Chargen {
    fn message_box(&mut self, w: &mut MemWorld<ResHost>, text: &[u8], then: Option<Confirm>) -> Res<()> {
        self.remove(w, Kind::Message)?;
        let mut s = load(w, Kind::Message, "confirm_p", (1, 1), &tags(&["BTN_OK", "BTN_CANCEL", "LB_MESSAGE"]))?;
        let (Some(lb), Some(ok), Some(cancel)) = (s.get("LB_MESSAGE"), s.get("BTN_OK"), s.get("BTN_CANCEL")) else {
            return Err(tsl_gui::Stop::Fault(s.panel));
        };
        w.w8(lb + tsl_gui::obj::listbox::SOUND, 1)?;
        Edit { w }.description_item(&mut s, "LB_MESSAGE", "LB_MESSAGE item")?;
        let Some(label) = s.get("LB_MESSAGE item") else { return Err(tsl_gui::Stop::Fault(lb)) };
        w.tcall(F_PANEL_CENTER, s.panel, &[])?;
        let kept = (w.rext(s.panel + tsl_gui::obj::panel::EXTENT)?, w.rext(lb + control::EXTENT)?);
        // : OK shown (flag 4), Cancel with flags 2 and 4.
        let cancel_on = then.is_some();
        let mut e = Edit { w };
        e.visible(&s, "BTN_OK", true)?;
        e.visible(&s, "BTN_CANCEL", cancel_on)?;
        // virtual method.
        let params = label + tsl_gui::obj::label::TEXT + text::PARAMS;
        e.text_at(params, text)?;
        w.tcall(F_SET_FONT_RENAME, params, &[])?;
        message_layout(w, s.panel, (ok, cancel, lb, label), kept, cancel_on)?;
        Edit { w }.active(&s, "BTN_OK")?;
        self.confirm = then;
        self.add(w, s, 1)
    }

    /// A key on the message box. The manager's HandleInputEvent gives the top modal panel the key's event:
    /// Escape's 0xdf becomes back (0x28); CSWGuiMessageBox::virtual method answers back
    /// with Cancel when the box allows it and OK when it does not; accept (0x27, Enter) is not one of its events, so the
    /// panel's own HandleInputEvent hands it to the box's active control: OK, which the box made active, or
    /// Cancel once the mouse has moved the activity there. (Backspace is taken as back too, as the other screens here do.)
    fn message_key(&mut self, w: &mut MemWorld<ResHost>, key: winit::keyboard::KeyCode) -> Res<()> {
        use winit::keyboard::KeyCode::*;
        let Some(s) = self.screen(Kind::Message) else { return Ok(()) };
        let (panel, cancel) = (s.panel, s.get("BTN_CANCEL"));
        let allow_cancel = self.confirm.is_some();
        match key {
            Enter | NumpadEnter => {
                let active = w.vcall(panel, 0x44, &[])?;
                let ok = cancel.is_none_or(|c| c != active) || !allow_cancel;
                self.say(format!("key Enter on the message box: accept (0x27) to its active control {active:#x} ({}): {}", if ok { "BTN_OK" } else { "BTN_CANCEL" }, if ok { "OK" } else { "Cancel" }));
                self.message_done(w, ok)
            }
            Escape | Backspace => {
                let mut b = tsl_render::message_box::MessageBox::default();
                b.set_allow_cancel(u32::from(allow_cancel));
                b.input(tsl_render::message_box::EV_BACK, 1);
                let ok = b.flags & 1 != 0;
                self.say(format!("key {key:?} on the message box: back (0x28), Cancel {}: answered {}", if allow_cancel { "allowed" } else { "not allowed" }, if ok { "OK" } else { "Cancel" }));
                self.message_done(w, ok)
            }
            _ => Ok(()),
        }
    }

    /// Whether Escape should be handled by the active Character Creation / Level-Up screen
    /// (any modal box, feats pop-up, or non-root chargen/level-up step) instead of exiting the
    /// front-end viewer.
    pub fn modal_up(&self) -> bool {
        matches!(self.front(), Some(k) if k != Kind::MainMenu)
    }

    /// The box's OK runs the callback; Cancel (0x1f7) doesn't.
    fn message_done(&mut self, w: &mut MemWorld<ResHost>, ok: bool) -> Res<()> {
        self.remove(w, Kind::Message)?;
        match (self.confirm.take(), ok) {
            (Some(Confirm::SkillsAccept), true) => self.skills_done(w),
            (Some(Confirm::PanelCancel), true) => {
                self.step = 0;
                self.clear_stats(w)?;
                self.switch(w, Mode::QuickOrCustom)
            }
            _ => Ok(()),
        }
    }
}

/// A message box (CSWGuiMessageBox, confirm_p) built and fitted as `Chargen::message_box` does
/// for the other screens that raise one (the save and load screen's confirmations: gui_saveload.rs):
/// the panel (not added), its OK and Cancel buttons (Cancel shown if `cancel_on`).
pub(crate) fn build_message_box(w: &mut MemWorld<ResHost>, text: &[u8], cancel_on: bool) -> Res<(u32, u32, u32)> {
    build_message_box_with(w, text, cancel_on, None, None)
}

/// `build_message_box` with the texts of the OK and Cancel buttons set before the fit (CSWGuiTutorial's
/// ShowHelp sets them through CSWGuiTextParams::SetStrRef on the box's buttons: gui_pazaak.rs).
pub(crate) fn build_message_box_with(w: &mut MemWorld<ResHost>, text: &[u8], cancel_on: bool, ok_text: Option<&[u8]>, cancel_text: Option<&[u8]>) -> Res<(u32, u32, u32)> {
    build_message_box_full(w, text, cancel_on, ok_text, cancel_text, None, None)
}

const ICON_EXTENT: tsl_gui::Extent = tsl_gui::Extent { left: 0, top: 10, width: 0x20, height: 0x20 };

pub(crate) fn build_message_box_full(
    w: &mut MemWorld<ResHost>,
    text: &[u8],
    cancel_on: bool,
    ok_text: Option<&[u8]>,
    cancel_text: Option<&[u8]>,
    base_font: Option<&str>,
    icon: Option<&[u8]>,
) -> Res<(u32, u32, u32)> {
    let mut s = load(w, Kind::Message, "confirm_p", (1, 1), &tags(&["BTN_OK", "BTN_CANCEL", "LB_MESSAGE"]))?;
    let (Some(lb), Some(ok), Some(cancel)) = (s.get("LB_MESSAGE"), s.get("BTN_OK"), s.get("BTN_CANCEL")) else {
        return Err(tsl_gui::Stop::Fault(s.panel));
    };
    w.w8(lb + tsl_gui::obj::listbox::SOUND, 1)?;
    // : the icon label made, hidden and added after the layout's controls. Only a box that shows
    // an icon makes it here (no other box of the viewer sets flag 0x10, and a hidden label draws nothing).
    let icon = icon.filter(|name| !name.is_empty());
    let icon_label = match icon {
        Some(_) => {
            let l = w.new_control(Class::Label)?;
            set_extent(w, l, ICON_EXTENT)?;
            w.wbits(l + control::FLAGS, control::VISIBLE, 0)?;
            w.tcall(F_PANEL_ADD_CONTROL, s.panel, &[l])?;
            w.reset_scratch();
            Some(l)
        }
        None => None,
    };
    Edit { w }.description_item(&mut s, "LB_MESSAGE", "LB_MESSAGE item")?;
    let Some(label) = s.get("LB_MESSAGE item") else { return Err(tsl_gui::Stop::Fault(lb)) };
    w.tcall(F_PANEL_CENTER, s.panel, &[])?;
    if let Some(l) = icon_label {
        use tsl_gui::fpu::ftol;
        let scale = gui_scale(w.ri16(w.manager + tsl_gui::obj::manager::WIDTH)? as i32) as f64;
        let mut le = w.rext(l + control::EXTENT)?;
        le.width = ftol(le.width as f64 * scale);
        le.height = ftol(le.height as f64 * scale);
        set_extent(w, l, le)?;
    }
    let kept = (w.rext(s.panel + tsl_gui::obj::panel::EXTENT)?, w.rext(lb + control::EXTENT)?);
    let params = label + tsl_gui::obj::label::TEXT + text::PARAMS;
    if let Some(font) = base_font {
        let r = w.scratch(16)?;
        w.write(r, &tsl_gui::funcs::draw::resref_of(font.as_bytes()))?;
        w.tcall(tsl_gui::funcs::draw::F_TEXT_SET_BASE_FONT, params, &[r])?;
        w.reset_scratch();
    }
    if let (Some(l), Some(name)) = (icon_label, icon) {
        let border = l + tsl_gui::obj::label::BORDER;
        let r = w.scratch(16)?;
        w.write(r, &tsl_gui::funcs::draw::resref_of(name))?;
        w.tcall(F_BORDER_SET_FILL, border + tsl_gui::obj::border::PARAMS, &[r, 0])?;
        w.reset_scratch();
        w.wbits(border + tsl_gui::obj::border::FLAGS, 3, 2)?;
        w.wbits(l + control::FLAGS, control::VISIBLE, control::VISIBLE)?;
    }
    let mut e = Edit { w };
    e.visible(&s, "BTN_OK", true)?;
    e.visible(&s, "BTN_CANCEL", cancel_on)?;
    e.text_at(params, text)?;
    if let Some(t) = ok_text {
        e.text_at(ok + tsl_gui::obj::button::TEXT + text::PARAMS, t)?;
    }
    if let Some(t) = cancel_text {
        e.text_at(cancel + tsl_gui::obj::button::TEXT + text::PARAMS, t)?;
    }
    w.tcall(F_SET_FONT_RENAME, params, &[])?;
    message_layout_with(w, s.panel, (ok, cancel, lb, label), kept, cancel_on, icon_label, false)?;
    Edit { w }.active(&s, "BTN_OK")?;
    Ok((s.panel, ok, cancel))
}

/// The tutorial message box, CSWGuiMessageBox's constructor with its second argument set (the
/// datapad box, datapad_p; CGuiInGame ): BTN_OK, BTN_CANCEL and LB_MESSAGE loaded, the panel's own
/// fill taken off, the item label (extent 0, 10, 32 x 32, hidden, added to the panel, then initialized like
/// the list's prototype with alpha 1), the panel centred, the label's width and height scaled, and the
/// extents the fit starts from kept (the panel's and the list's). Then fit
/// (`message_layout`, the same function as the other box's) over `text`. Returns (panel, ok, cancel).
/// The caller adds the panel and runs `datapad_added`.
pub(crate) fn build_datapad_box(w: &mut MemWorld<ResHost>, text: &[u8], cancel_on: bool) -> Res<(u32, u32, u32)> {
    build_datapad_box_with(w, text, cancel_on, None)
}

/// `build_datapad_box` with what DisplayDatapad does to the message text before its text: `look` is
/// CSWGuiTextParams::SetAlignment(alignment) and on the text
/// virtual method's SetFontRename then takes the font back to the base font's sized name when they differ.
pub(crate) fn build_datapad_box_with(w: &mut MemWorld<ResHost>, text: &[u8], cancel_on: bool, look: Option<(u32, &str)>) -> Res<(u32, u32, u32)> {
    let mut s = load(w, Kind::Message, "datapad_p", (1, 1), &tags(&["BTN_OK", "BTN_CANCEL", "LB_MESSAGE"]))?;
    let (Some(lb), Some(ok), Some(cancel)) = (s.get("LB_MESSAGE"), s.get("BTN_OK"), s.get("BTN_CANCEL")) else {
        return Err(tsl_gui::Stop::Fault(s.panel));
    };
    // The panel's fill emptied (CSWGuiBorderParams::SetFillImage with an empty CResRef).
    let border = w.r32(s.panel + tsl_gui::obj::panel::BORDER)?;
    if border != 0 {
        let r = w.scratch(16)?;
        w.write(r, &tsl_gui::funcs::draw::resref_of(b""))?;
        w.tcall(F_BORDER_SET_FILL, border + tsl_gui::obj::border::PARAMS, &[r, 0])?;
        w.reset_scratch();
    }
    w.w8(lb + tsl_gui::obj::listbox::SOUND, 1)?;
    // LB_MESSAGE's item label, matching build_message_box_full (R2-48).
    Edit { w }.description_item(&mut s, "LB_MESSAGE", "LB_MESSAGE item")?;
    let Some(label) = s.get("LB_MESSAGE item") else { return Err(tsl_gui::Stop::Fault(lb)) };
    w.tcall(F_PANEL_CENTER, s.panel, &[])?;
    let kept = (w.rext(s.panel + tsl_gui::obj::panel::EXTENT)?, w.rext(lb + control::EXTENT)?);
    let mut e = Edit { w };
    e.visible(&s, "BTN_OK", true)?;
    e.visible(&s, "BTN_CANCEL", cancel_on)?;
    let params = label + tsl_gui::obj::label::TEXT + text::PARAMS;
    if let Some((alignment, font)) = look {
        w.tcall(F_TEXT_SET_ALIGNMENT, params, &[alignment])?;
        let r = w.scratch(16)?;
        w.write(r, &tsl_gui::funcs::draw::resref_of(font.as_bytes()))?;
        w.tcall(tsl_gui::funcs::draw::F_TEXT_SET_FONT, params, &[r])?;
        w.reset_scratch();
    }
    let mut e = Edit { w };
    e.text_at(params, text)?;
    w.tcall(F_SET_FONT_RENAME, params, &[])?;
    message_layout_with(w, s.panel, (ok, cancel, lb, label), kept, cancel_on, None, true)?;
    Edit { w }.active(&s, "BTN_OK")?;
    Ok((s.panel, ok, cancel))
}

/// CSWGuiTextParams::SetAlignment.
const F_TEXT_SET_ALIGNMENT: u32 = 0x0041_6fa0;

/// CSWGuiMessageBox::virtual method with the datapad flag: the panel's fill is `pnl_datapad`
/// then CSWGuiPanel's OnPanelAdded. (The input class, the pause and the
/// mouse on the button are the client's.)
pub(crate) fn datapad_added(w: &mut MemWorld<ResHost>, panel: u32) -> Res<()> {
    let border = w.r32(panel + tsl_gui::obj::panel::BORDER)?;
    if border != 0 {
        let r = w.scratch(16)?;
        w.write(r, &tsl_gui::funcs::draw::resref_of(DATAPAD_FILL.as_bytes()))?;
        w.tcall(F_BORDER_SET_FILL, border + tsl_gui::obj::border::PARAMS, &[r, 0])?;
        w.reset_scratch();
    }
    w.tcall(F_PANEL_ADDED, panel, &[])?;
    w.reset_scratch();
    Ok(())
}

/// The datapad box's panel fill.
pub(crate) const DATAPAD_FILL: &str = "pnl_datapad";
const F_PANEL_ADD_CONTROL: u32 = 0x0040_fd80;
const F_PANEL_ADDED: u32 = 0x0040_f3c0;

/// SetExtent with `e`.
fn set_extent(w: &mut MemWorld<ResHost>, c: u32, e: tsl_gui::Extent) -> Res<()> {
    let at = w.scratch(16)?;
    w.wext(at, e)?;
    w.vcall(c, V_SET_EXTENT, &[at])?;
    w.reset_scratch();
    Ok(())
}

/// : the message box fitted to its text. From the kept extents: without Cancel the
/// panel loses the Cancel row (its height and 2 scaled) and moves down half of it; each shown
/// button 100 wide (scaled), 10 wider until its text is one line, plus twice its border's inner
/// offset, the panel at least as wide less 2, the two buttons as wide as the wider; the list as
/// much wider as the panel; then while the text needs scrolling and the panel is under 440 x
/// 280 (scaled): 40 wider (when over 160 tall) and a line taller, re-centred; the scroll bar
/// (16 scaled) only if it still scrolls; OK under the list (4 down), Cancel under OK (2 down)
/// both centred; CenterPanel.
fn message_layout(
    w: &mut MemWorld<ResHost>,
    panel: u32,
    controls: (u32, u32, u32, u32),
    kept: (tsl_gui::Extent, tsl_gui::Extent),
    cancel_on: bool,
) -> Res<()> {
    message_layout_with(w, panel, controls, kept, cancel_on, None, false)
}

/// `message_layout` with the icon's flag and datapad flag, matching
/// verbatim (R2-48).
fn message_layout_with(
    w: &mut MemWorld<ResHost>,
    panel: u32,
    (ok, cancel, lb, label): (u32, u32, u32, u32),
    (kept_panel, kept_list): (tsl_gui::Extent, tsl_gui::Extent),
    cancel_on: bool,
    icon: Option<u32>,
    datapad: bool,
) -> Res<()> {
    use tsl_gui::fpu::ftol;
    use tsl_gui::obj::{button, listbox};
    let width = w.ri16(w.manager + tsl_gui::obj::manager::WIDTH)? as i32;
    let sc = gui_scale(width) as f64;
    let (mut p, mut l) = (kept_panel, kept_list);
    if icon.is_some() {
        p.height = ftol(sc * 32.0 + p.height as f64);
        l.top = ftol(sc * 32.0 + l.top as f64);
        p.top = ftol(p.top as f64 - sc * 16.0);
    }
    // Flags 4 set and 8 clear (the constructor's): only flag 2 (Cancel) matters.
    if !cancel_on {
        let ch = w.rext(cancel + control::EXTENT)?.height;
        p.height = ftol(p.height as f64 - (ch as f64 + sc * 2.0));
        p.top = ftol(((ch + 2) / 2) as f64 * sc + p.top as f64);
    }
    let shown = |w: &mut MemWorld<ResHost>, c: u32| -> Res<bool> { Ok(w.r32(c + control::FLAGS)? & control::VISIBLE != 0) };
    let fit = |w: &mut MemWorld<ResHost>, b: u32, p: &mut tsl_gui::Extent| -> Res<tsl_gui::Extent> {
        let mut e = w.rext(b + control::EXTENT)?;
        e.width = ftol(sc * 100.0);
        set_extent(w, b, e)?;
        let t = b + button::TEXT;
        while w.vcall(t, 0x08, &[])? != w.tcall(F_TEXT_LINE_HEIGHT, t, &[])? {
            e.width += 10;
            set_extent(w, b, e)?;
        }
        let inner = w.ri32(b + button::BORDER + tsl_gui::obj::border::INNER_OFFSET)?;
        e.width = ftol((inner << 1) as f64 * sc + e.width as f64);
        set_extent(w, b, e)?;
        p.width = p.width.max(e.width - 2);
        Ok(e)
    };
    let ok_on = shown(w, ok)?;
    if ok_on {
        fit(w, ok, &mut p)?;
    }
    if shown(w, cancel)? {
        let c = fit(w, cancel, &mut p)?;
        if ok_on {
            let mut o = w.rext(ok + control::EXTENT)?;
            if o.width < c.width {
                o.width = c.width;
                set_extent(w, ok, o)?;
            } else if o.width > c.width {
                // OK's whole extent (the place is set again below).
                set_extent(w, cancel, o)?;
            }
        }
    }
    if datapad {
        p.height = ftol(sc * 300.0);
        p.width = ftol(sc * 400.0);
        p.left = (width / 2) - (p.width / 2);
    }
    l.width += p.width - kept_panel.width;
    set_extent(w, panel, p)?;
    if datapad {
        l.height = ftol(sc * 208.0);
        l.width = ftol(sc * 334.0);
        l.left = ftol(sc * 33.0);
        l.top = ftol(sc * 27.0);
    }
    set_extent(w, lb, l)?;
    w.tcall(F_LB_BAR_EXTENT, lb, &[ftol(sc * 16.0) as u32, 1])?;
    message_fill(w, lb, label)?;
    let bar = w.r32(lb + listbox::SCROLLBAR + control::EXTENT + 8)?;
    w.tcall(F_LB_BAR_EXTENT, lb, &[0, 1])?;
    if w.tcall(F_LB_TEXT_MODE, lb, &[])? != 0 {
        let line = w.tcall(F_TEXT_LINE_HEIGHT, label + tsl_gui::obj::label::TEXT, &[])? as i32;
        while w.tcall(F_LB_TEXT_MODE, lb, &[])? != 0 {
            if !(sc * 440.0 > p.width as f64 || sc * 280.0 > p.height as f64) {
                break;
            }
            if p.height > 0xa0 && sc * 440.0 > p.width as f64 {
                l.width += 0x28;
                p.width += 0x28;
                p.left -= 0x14;
                set_extent(w, lb, l)?;
                message_fill(w, lb, label)?;
                if w.tcall(F_LB_TEXT_MODE, lb, &[])? == 0 {
                    break;
                }
            }
            if sc * 280.0 > p.height as f64 {
                l.height += line;
                p.height += line;
                p.top -= line / 2;
                set_extent(w, lb, l)?;
                message_fill(w, lb, label)?;
            }
        }
        set_extent(w, panel, p)?;
    }
    if w.tcall(F_LB_TEXT_MODE, lb, &[])? != 0 {
        w.tcall(F_LB_BAR_EXTENT, lb, &[bar, 1])?;
        message_fill(w, lb, label)?;
    }
    let half = w.ri32(panel + tsl_gui::obj::panel::EXTENT + 8)? / 2;
    if let Some(ic) = icon {
        let mut ie = w.rext(ic + control::EXTENT)?;
        ie.left = half - ie.width / 2;
        set_extent(w, ic, ie)?;
    }
    let le = w.rext(lb + control::EXTENT)?;
    let mut o = w.rext(ok + control::EXTENT)?;
    if datapad {
        o.top = ftol(sc * 245.0);
        o.height = ftol(sc * 28.0);
        o.width = ftol(sc * 120.0);
        o.left = (p.width / 2) - (o.width / 2);
    } else {
        o.top = le.top + 4 + le.height;
        o.left = half - o.width / 2;
    }
    set_extent(w, ok, o)?;
    let o = w.rext(ok + control::EXTENT)?;
    let mut c = w.rext(cancel + control::EXTENT)?;
    c.top = o.top + o.height + 2;
    c.left = half - c.width / 2;
    set_extent(w, cancel, c)?;
    w.tcall(F_PANEL_CENTER, panel, &[])?;
    w.reset_scratch();
    Ok(())
}

/// : the message label as wide as the list's item area (less its padding twice)
/// as tall as its text (a line when empty), the list's one item, selected.
fn message_fill(w: &mut MemWorld<ResHost>, lb: u32, label: u32) -> Res<()> {
    use tsl_gui::obj::listbox;
    let mut e = w.rext(label + control::EXTENT)?;
    e.width = w.ri32(lb + listbox::INNER_WIDTH)? - 2 * w.r8(lb + listbox::PADDING)? as i32;
    set_extent(w, label, e)?;
    let t = label + tsl_gui::obj::label::TEXT;
    let s = w.r32(t + text::PARAMS)?;
    let empty = s == 0 || w.r8(s)? == 0;
    e.height = if empty { w.tcall(F_TEXT_LINE_HEIGHT, t, &[])? } else { w.vcall(t, 0x08, &[])? } as i32;
    set_extent(w, label, e)?;
    let items = w.scratch(4)?;
    w.w32(items, label)?;
    w.tcall(F_LB_SET_ITEMS_ARRAY, lb, &[items, 1, 0, 0, 0])?;
    w.tcall(F_LB_SELECT_CONTROL, lb, &[label, 0])?;
    w.reset_scratch();
    Ok(())
}

/// : the GUI's scale for its width (1 + 0.5 per whole 1024 pixels past 1022).
fn gui_scale(width: i32) -> f32 {
    ((width - 0x3fe).max(0) / 1024) as f32 * 0.5 + 1.0
}

/// A chart row's size (CSWGuiSkillFlow::SetExtent): ftol(262 * width / 800), ftol(44 * the GUI
/// scale).
fn flow_size(width: i32) -> (i32, i32) {
    let sx = (width as f64 / 800.0) as f32;
    ((262.0 * sx as f64) as i32, (44.0 * gui_scale(width) as f64) as i32)
}

/// A chart row's three cells as CSWGuiSkillFlow::SetExtent
/// lays them out for the row at (left, top), `row_w` x `row_h`: (h - 4) square, 2 down, at left, left + (w - h) / 2
/// and left + (w - h) (C's division).
fn flow_cells(left: i32, top: i32, row_w: i32, row_h: i32) -> [tsl_gui::rect::Extent; 3] {
    let side = row_h - 4;
    [left, left + (row_w - row_h) / 2, left + (row_w - row_h)].map(|x| tsl_gui::rect::Extent { left: x, top: top + 2, width: side, height: side })
}

/// `redemption --gui NAME` for the new game's screens: the clicks from the main menu that reach
/// each (the custom path with the Guardian, slot 3, and the recommended attributes, skills and
/// feats on the way).
pub fn screen_named(name: &str) -> Option<Vec<&'static str>> {
    const CUSTOM: [&str; 3] = ["BTN_NEWGAME", "BTN_SEL3", "CUST_CHAR_BTN"];
    let mut v: Vec<&'static str> = match name {
        "newgame" => return Some(Vec::new()),
        "classsel" => return Some(vec!["BTN_NEWGAME"]),
        "maincg" | "chargen" => return Some(vec!["BTN_NEWGAME", "BTN_SEL3"]),
        "quickpnl" | "quick" => return Some(vec!["BTN_NEWGAME", "BTN_SEL3", "QUICK_CHAR_BTN"]),
        "custpnl" | "custom" => return Some(CUSTOM.to_vec()),
        _ => CUSTOM.to_vec(),
    };
    let tail: &[&'static str] = match name {
        "portcust" | "portrait" => &["BTN_STEPNAME1"],
        "abchrgen" | "attributes" => &["BTN_STEPNAME1", "BTN_ACCEPT", "BTN_STEPNAME2"],
        "skchrgen" | "skills" => &["BTN_STEPNAME1", "BTN_ACCEPT", "BTN_STEPNAME2", "BTN_RECOMMENDED", "BTN_ACCEPT", "BTN_STEPNAME3"],
        "ftchrgen" | "feats" => &["BTN_STEPNAME1", "BTN_ACCEPT", "BTN_STEPNAME2", "BTN_RECOMMENDED", "BTN_ACCEPT", "BTN_STEPNAME3", "BTN_RECOMMENDED", "BTN_ACCEPT", "BTN_STEPNAME4"],
        "name" | "namecg" => &[
            "BTN_STEPNAME1",
            "BTN_ACCEPT",
            "BTN_STEPNAME2",
            "BTN_RECOMMENDED",
            "BTN_ACCEPT",
            "BTN_STEPNAME3",
            "BTN_RECOMMENDED",
            "BTN_ACCEPT",
            "BTN_STEPNAME4",
            "BTN_RECOMMENDED",
            "BTN_ACCEPT",
            "BTN_STEPNAME5",
        ],
        _ => return None,
    };
    v.extend_from_slice(tail);
    Some(v)
}

impl Chargen {
    /// A key on the front screen, as its HandleInputEvent takes the game's events:
    /// Enter is accept (0x27), Backspace back (0x28; in the name's edit box it deletes)
    /// Left/Right the portrait's arrows and the selected row's minus/plus, Up/Down the row.
    pub fn key(&mut self, w: &mut MemWorld<ResHost>, key: winit::keyboard::KeyCode) -> Res<()> {
        use winit::keyboard::KeyCode::*;
        let Some(front) = self.front() else { return Ok(()) };
        if front == Kind::Message {
            return self.message_key(w, key);
        }
        // The feats pop-up: accept (0x27) closes it; the back key (0x28, which Escape's 0xdf
        // becomes in the manager's HandleInputEvent) is not one of its events, so Escape leaves it up.
        if front == Kind::SkillInfo {
            return match key {
                Enter | NumpadEnter if crate::gui_skillinfo::SkillInfo::closes(0x27) => {
                    self.say("key Enter on the feats pop-up: accept (0x27) closes it".to_string());
                    self.skill_info_done(w)
                }
                Escape | Backspace => {
                    self.say(format!("key {key:?} on the feats pop-up: back (0x28) is not one of its events: it stays up"));
                    Ok(())
                }
                _ => Ok(()),
            };
        }
        // The screens whose handler is standalone take the key as the game's event (gui_chargen_events.rs).
        if let Some(event) = events::key_event(key)
            && self.uses_panel_flow(front)
        {
            self.say(format!("key {key:?} on {front:?}: event {event:#x}"));
            self.event(w, event, 1)?;
            return Ok(());
        }
        let accept = match front {
            Kind::MainMenu => "BTN_NEWGAME",
            Kind::ClassSel => "",
            Kind::QuickOrCustom => "QUICK_CHAR_BTN",
            Kind::Quick | Kind::Custom => "",
            Kind::Name => "END_BTN",
            Kind::MainCg => "",
            _ => "BTN_ACCEPT",
        };
        match key {
            Enter | NumpadEnter => {
                if matches!(front, Kind::Quick | Kind::Custom) {
                    let n = self.step;
                    return self.step_clicked(w, n);
                }
                if let Kind::ClassSel = front {
                    let i = self.class_hover.unwrap_or(0);
                    return self.choose_class(w, i);
                }
                if !accept.is_empty() {
                    return self.press(w, front, accept);
                }
            }
            Escape => {
                let back = match front {
                    Kind::Name | Kind::Quick | Kind::Custom | Kind::QuickOrCustom | Kind::ClassSel | Kind::Portrait | Kind::Abilities | Kind::Skills | Kind::Feats | Kind::LevelUpPanel | Kind::Powers => "BTN_BACK",
                    _ => return Ok(()),
                };
                return self.press(w, front, back);
            }
            Backspace => {
                if front == Kind::Name {
                    return self.typed(w, "\u{8}");
                }
                let back = match front {
                    Kind::Quick | Kind::Custom | Kind::QuickOrCustom | Kind::ClassSel | Kind::Portrait | Kind::Abilities | Kind::Skills | Kind::Feats => "BTN_BACK",
                    _ => return Ok(()),
                };
                return self.press(w, front, back);
            }
            ArrowLeft | ArrowRight => {
                let up = key == ArrowRight;
                match front {
                    Kind::Portrait => return self.portrait_step(w, if up { 1 } else { -1 }),
                    Kind::Abilities => {
                        if self.levelup.is_some() {
                            let row = self.ability_row;
                            if let Some(p) = self.lu_mut().point_buy.as_mut() {
                                if up { p.raise(row); } else { p.lower(row); }
                            }
                            return self.lu_show_abilities(w);
                        }
                        return self.ability_step(w, self.ability_row, up);
                    }
                    Kind::Skills => return self.skill_step(w, self.skill_row, up),
                    Kind::ClassSel => {
                        let i = self.class_hover.unwrap_or(0) as i32 + if up { 1 } else { -1 };
                        return self.class_highlight(w, i.rem_euclid(6) as usize);
                    }
                    _ => {}
                }
            }
            ArrowUp | ArrowDown => {
                let down = key == ArrowDown;
                match front {
                    Kind::Abilities => {
                        self.ability_row = (self.ability_row as i32 + if down { 1 } else { -1 }).rem_euclid(6) as usize;
                        if self.levelup.is_some() {
                            return self.lu_show_abilities(w);
                        }
                        return self.show_abilities(w);
                    }
                    Kind::Skills => {
                        self.skill_row = (self.skill_row as i32 + if down { 1 } else { -1 }).rem_euclid(8) as usize;
                        return self.show_skills(w);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Chargen, Kind, Mode};
    use tsl_gui::mem::{Draw, MemWorld};
    use tsl_gui::world::Mem;

    fn world() -> Option<MemWorld<crate::gui::ResHost>> {
        let game = tsl_render::steam_install()?;
        crate::gui::Gui::world(&game, None, 1280, 720).ok()
    }

    fn texts(w: &mut MemWorld<crate::gui::ResHost>, panels: &[u32]) -> Vec<String> {
        let m = w.manager;
        w.tcall(crate::gui::F_DETERMINE_NEED_TO_DRAW, m, &[]).expect("draw decision");
        for &p in panels {
            w.tcall(crate::gui::F_PANEL_DRAW, p, &[1f32.to_bits()]).expect("draw");
            w.reset_scratch();
        }
        w.take_draws()
            .into_iter()
            .filter_map(|d| match d {
                Draw::Text { string, .. } if !string.text.is_empty() => Some(String::from_utf8_lossy(&string.text).into_owned()),
                _ => None,
            })
            .collect()
    }

    /// The main menu buttons' event 0: the hovered button's text turns the highlight and
    /// stays so when the hover moves on.
    #[test]
    fn a_main_menu_button_lights_under_the_hover() {
        let Some(mut w) = world() else { return };
        let mut c = Chargen::new(&mut w, 7).expect("the new game");
        c.views_on = false;
        let b = c.screen(Kind::MainMenu).and_then(|s| s.get("BTN_LOADGAME")).expect("BTN_LOADGAME");
        let colour = |w: &mut MemWorld<crate::gui::ResHost>| {
            let p = crate::gui_menu::text_params(tsl_gui::snapshot::Class::Button, b);
            [0, 4, 8].map(|i| w.rf32(p + tsl_gui::obj::text::P_COLOR + i).unwrap())
        };
        assert_ne!(colour(&mut w), tsl_render::gui_colours::HIGHLIGHT);
        c.hover_tag(&mut w, "BTN_LOADGAME").unwrap();
        assert_eq!(colour(&mut w), tsl_render::gui_colours::HIGHLIGHT);
        c.hover_tag(&mut w, "BTN_MOVIES").unwrap();
        assert_eq!(colour(&mut w), tsl_render::gui_colours::HIGHLIGHT);
    }

    /// The quick path: New Game, the class selection's highlight text, the female Consular, the
    /// quick character's stats on the main panel, a portrait, a random name, Play: the
    /// character file loads back with those choices.
    #[test]
    fn the_quick_path_writes_the_character_file() {
        let Some(mut w) = world() else { return };
        let mut c = Chargen::new(&mut w, 7).expect("the new game");
        c.views_on = false;
        assert_eq!(c.front(), Some(Kind::MainMenu));
        c.press_tag(&mut w, "BTN_NEWGAME").unwrap();
        assert_eq!(c.front(), Some(Kind::ClassSel));
        c.hover_tag(&mut w, "BTN_SEL6").unwrap();
        let shown = texts(&mut w, &c.panels());
        assert!(shown.iter().any(|t| t == "Female Jedi Consular"), "{shown:?}");
        c.press_tag(&mut w, "BTN_SEL6").unwrap();
        assert_eq!(c.front(), Some(Kind::QuickOrCustom));
        c.press_tag(&mut w, "QUICK_CHAR_BTN").unwrap();
        assert_eq!((c.front(), c.mode, c.step), (Some(Kind::Quick), Mode::Quick, 0));
        let st = c.character.as_ref().unwrap().stats.clone();
        assert_eq!(st.base, [10, 14, 14, 12, 14, 14]);
        let shown = texts(&mut w, &c.panels());
        assert!(shown.iter().any(|t| t == "14") && shown.iter().any(|t| t.starts_with("Jedi Consular")), "{shown:?}");
        // Only the current step's button works.
        assert!(c.press_tag(&mut w, "BTN_STEPNAME2").is_err());
        c.press_tag(&mut w, "BTN_STEPNAME1").unwrap();
        assert_eq!(c.front(), Some(Kind::Portrait));
        c.press_tag(&mut w, "BTN_ARRR").unwrap();
        c.press_tag(&mut w, "BTN_ACCEPT").unwrap();
        assert_eq!((c.front(), c.step), (Some(Kind::Quick), 1));
        let portrait = c.character.as_ref().unwrap().stats.portrait_id;
        c.press_tag(&mut w, "BTN_STEPNAME2").unwrap();
        assert_eq!(c.front(), Some(Kind::Name));
        assert!(!c.name.is_empty());
        c.typed(&mut w, "\u{8}\u{8}").unwrap();
        c.typed(&mut w, "zz").unwrap();
        let name = c.name.clone();
        c.press_tag(&mut w, "END_BTN").unwrap();
        assert_eq!(c.step, 2);
        c.press_tag(&mut w, "BTN_STEPNAME3").unwrap();
        let bic = c.bic.clone().expect("the character file");
        let f = tsl_world::gff::File::new(&bic).expect("a GFF");
        use tsl_world::gff::{Reader, Reads};
        let top = f.top_level().unwrap_or(0);
        assert_eq!((f.byte(top, "Gender", 9).1, f.word(top, "PortraitId", 0).1), (1, portrait));
        let rules = tsl_render::area::world_rules(&w.host.res);
        let (pc, _) = tsl_world::git::load_player_character(&f, top, &mut tsl_world::ObjectIds::default(), &w.host.res.resman, &tsl_world::NoTalk, &rules).expect("loads");
        assert_eq!(pc.stats.rules.slot_class(0), 4);
        assert_eq!(pc.stats.first_name.strings.first().map(|s| s.1.clone()), Some(name));
    }

    #[test]
    fn the_class_buttons_grow_when_highlighted() {
        let Some(mut w) = world() else { return };
        let mut c = Chargen::new(&mut w, 1).expect("the new game");
        c.views_on = false;
        c.press_tag(&mut w, "BTN_NEWGAME").unwrap();
        let s = c.screen(Kind::ClassSel).unwrap();
        let (one, three, panel) = (s.get("BTN_SEL1").unwrap(), s.get("BTN_SEL3").unwrap(), s.panel);
        let top = |w: &mut MemWorld<crate::gui::ResHost>, b: u32| w.rext(b + tsl_gui::obj::control::EXTENT).unwrap();
        let (a1, a3) = (top(&mut w, one), top(&mut w, three));
        w.tcall(super::F_PANEL_SET_ACTIVE, panel, &[three, 0]).unwrap();
        for _ in 0..15 {
            c.frame(&mut w, 1.0 / 30.0).unwrap();
        }
        let (b1, b3) = (top(&mut w, one), top(&mut w, three));
        // 720 / 600: from 167 * 1.2 = 200 to 157 * 1.2 = 188 (each side), the first back down.
        assert_eq!((a3.top, b3.top), (200, 188), "{a3:?} -> {b3:?}");
        assert_eq!((b3.width - a3.width, b3.height - a3.height), (24, 24));
        assert!(b1.top > a1.top, "{a1:?} -> {b1:?}");
        // virtual method's body ran whole over the screen (chargen_panels_lifted::class_frame through gui_chargen_lift.rs).
        assert!(!c.said.iter().any(|s| s.contains("class selection frame")), "{:?}", c.said);
    }

    /// The custom path: each step's screen and its refusals (OK with attribute points left, a
    /// rank past the cap), the recommendations, the feats screen's pick, the name refused empty.
    #[test]
    fn the_custom_path_goes_step_by_step() {
        let Some(mut w) = world() else { return };
        let mut c = Chargen::new(&mut w, 3).expect("the new game");
        c.views_on = false;
        for tag in ["BTN_NEWGAME", "BTN_SEL3", "CUST_CHAR_BTN", "BTN_STEPNAME1", "BTN_ACCEPT", "BTN_STEPNAME2"] {
            c.press_tag(&mut w, tag).unwrap();
        }
        assert_eq!((c.front(), c.step), (Some(Kind::Abilities), 1));
        c.press_tag(&mut w, "BTN_ACCEPT").unwrap();
        assert_eq!(c.front(), Some(Kind::Message), "refused with points left");
        assert!(c.said.last().unwrap().contains("0xbe59"));
        // The box is modal: the screen under it takes nothing until OK.
        assert!(c.press_tag(&mut w, "BTN_RECOMMENDED").is_err());
        c.press_tag(&mut w, "BTN_OK").unwrap();
        assert_eq!(c.front(), Some(Kind::Abilities));
        c.press_tag(&mut w, "STR_PLUS_BTN").unwrap();
        c.press_tag(&mut w, "BTN_RECOMMENDED").unwrap();
        c.press_tag(&mut w, "BTN_ACCEPT").unwrap();
        assert_eq!((c.front(), c.step), (Some(Kind::Custom), 2));
        c.press_tag(&mut w, "BTN_STEPNAME3").unwrap();
        assert_eq!(c.front(), Some(Kind::Skills));
        c.press_tag(&mut w, "BTN_RECOMMENDED").unwrap();
        assert_eq!(c.character.as_ref().unwrap().stats.skill_points, 0);
        c.press_tag(&mut w, "BTN_ACCEPT").unwrap();
        c.press_tag(&mut w, "BTN_STEPNAME4").unwrap();
        // The gained feats' pop-up (CSWGuiSkillInfoBox) is modal over the feats screen: its OK first. The screen's
        // OnPanelAdded asked for the tutorial 0x12 first; none shown, the popup came at once (
        // outside a level up with the pause, logged).
        assert_eq!(c.front(), Some(Kind::SkillInfo));
        assert!(c.tutorials.contains(&0x12), "{:?}", c.tutorials);
        assert!(c.said.iter().any(|l| l.contains("SetPausedByCombat(0, 2, 0) outside a level up")), "{:?}", c.said);
        assert!(c.press_tag(&mut w, "BTN_ACCEPT").is_err(), "the screen under the pop-up takes nothing");
        c.press_tag(&mut w, "BTN_OK").unwrap();
        assert_eq!(c.front(), Some(Kind::Feats));
        c.press_tag(&mut w, "BTN_ACCEPT").unwrap();
        assert_eq!(c.front(), Some(Kind::Message), "refused with a pick left");
        c.press_tag(&mut w, "BTN_OK").unwrap();
        c.press_tag(&mut w, "BTN_RECOMMENDED").unwrap();
        // The recommended feats' pop-up (0xa510) is modal too.
        assert_eq!(c.front(), Some(Kind::SkillInfo));
        c.press_tag(&mut w, "BTN_OK").unwrap();
        c.press_tag(&mut w, "BTN_ACCEPT").unwrap();
        assert_eq!((c.front(), c.step), (Some(Kind::Custom), 4));
        let feats = c.character.as_ref().unwrap().stats.feats.clone();
        assert!(feats.contains(&84), "{feats:?}");
        c.press_tag(&mut w, "BTN_STEPNAME5").unwrap();
        c.name.clear();
        c.press_tag(&mut w, "END_BTN").unwrap();
        assert_eq!(c.front(), Some(Kind::Message), "an empty name refused");
        c.press_tag(&mut w, "BTN_OK").unwrap();
        assert_eq!(c.front(), Some(Kind::Name));
        c.typed(&mut w, "Ione").unwrap();
        c.press_tag(&mut w, "END_BTN").unwrap();
        // Back one step undoes nothing of the name; back at Play (step 5) to the name step.
        assert_eq!(c.step, 5);
        c.press_tag(&mut w, "BTN_BACK").unwrap();
        assert_eq!(c.step, 4);
        c.press_tag(&mut w, "BTN_STEPNAME5").unwrap();
        c.press_tag(&mut w, "END_BTN").unwrap();
        let s = c.character.as_ref().unwrap().stats.clone();
        assert_eq!((s.first_name.as_slice(), s.class(0)), (&b"Ione"[..], 3));
        c.press_tag(&mut w, "BTN_STEPNAME6").unwrap();
        assert!(c.bic.is_some());
        // Play takes the panels down: the class selection is what is left.
        assert_eq!(c.front(), Some(Kind::ClassSel));
    }

    /// The colour (three floats) at a text params'.
    fn colour_at(w: &mut MemWorld<crate::gui::ResHost>, params: u32) -> [f32; 3] {
        [0, 4, 8].map(|i| w.rf32(params + tsl_gui::obj::text::P_COLOR + i).unwrap())
    }

    fn global(g: u32) -> [f32; 3] {
        tsl_render::gui_colours::by_global(g).expect("a colour global")
    }

    #[test]
    fn the_step_lists_carry_what_the_lift_sets() {
        use tsl_gui::obj::{control, panel, text};
        use tsl_render::chargen_panels as l;
        let Some(mut w) = world() else { return };
        let mut c = Chargen::new(&mut w, 3).expect("the new game");
        c.views_on = false;
        for tag in ["BTN_NEWGAME", "BTN_SEL3", "CUST_CHAR_BTN"] {
            c.press_tag(&mut w, tag).unwrap();
        }
        c.show_steps(&mut w, 2).unwrap();
        assert!(!c.said.iter().any(|s| s.contains("step list")), "{:?}", c.said);
        let s = c.screen(Kind::Custom).unwrap();
        let get = |t: &str| s.get(t).unwrap_or_else(|| panic!("{t}"));
        let back = get("BTN_BACK");
        let flags = |w: &mut MemWorld<crate::gui::ResHost>, c: u32| w.r32(c + control::FLAGS).unwrap();
        let pulsing = |w: &mut MemWorld<crate::gui::ResHost>, params: u32| w.r32(params + text::P_FLAGS).unwrap() & 0x40 != 0;
        let border = |w: &mut MemWorld<crate::gui::ResHost>, b: u32| [0, 4, 8].map(|i| w.rf32(b + 0x98 + i).unwrap());
        let disabled = [0, 4, 8].map(|i| w.rf32(tsl_gui::addr::DISABLED_COLOR + i).unwrap());
        assert!(flags(&mut w, back) & control::ENABLED != 0);
        assert_eq!(colour_at(&mut w, back + 0x178), global(l::NORMAL));
        assert_eq!(border(&mut w, back), global(l::DARK));
        for (step, edge) in [(1, global(l::DARK)), (3, global(l::LIGHT)), (6, global(l::GREY))] {
            let (num, btn) = (get(&format!("LBL_NUM{step}")), get(&format!("BTN_STEPNAME{step}")));
            let current = step == 3;
            let own = [0, 4, 8].map(|i| w.rf32(btn + 0x178 + text::P_DEFAULT_COLOR + i).unwrap());
            let (label_colour, button_colour) = if current { (global(l::LIGHT), global(l::LIGHT)) } else { (disabled, own) };
            assert_eq!(colour_at(&mut w, num + 0xf0), label_colour, "LBL_NUM{step}");
            assert_eq!(colour_at(&mut w, btn + 0x178), button_colour, "BTN_STEPNAME{step}");
            assert_eq!(border(&mut w, btn), edge, "BTN_STEPNAME{step}");
            assert_eq!(flags(&mut w, num) & control::ENABLED != 0, current);
            assert_eq!(flags(&mut w, btn) & control::ENABLED != 0, current);
            assert_eq!((pulsing(&mut w, num + 0xf0), pulsing(&mut w, btn + 0x178)), (current, current));
        }
        assert_eq!(w.r32(s.panel + panel::ACTIVE).unwrap(), get("BTN_STEPNAME3"));
    }

    /// as the viewer runs it (chargen_panels_lifted::qorc_describe over the quick or custom panel):
    /// LB_DESC's only item is its item label, holding the talk table's 0xf1 (the quick character) when the panel comes
    /// up and 0xf2 (the custom one) under CUST_CHAR_BTN's highlight, selected; every framework call the standalone flow made ran.
    #[test]
    fn the_quick_or_custom_description_matches_flow() {
        use tsl_gui::obj::listbox;
        use tsl_gui::world::World as _;
        let Some(mut w) = world() else { return };
        let mut c = Chargen::new(&mut w, 3).expect("the new game");
        c.views_on = false;
        for tag in ["BTN_NEWGAME", "BTN_SEL3"] {
            c.press_tag(&mut w, tag).unwrap();
        }
        assert_eq!(c.front(), Some(Kind::QuickOrCustom));
        for (hover, strref) in [(None, 0xf1), (Some("CUST_CHAR_BTN"), 0xf2)] {
            if let Some(t) = hover {
                c.hover_tag(&mut w, t).unwrap();
            }
            assert!(!c.said.iter().any(|s| s.contains("description")), "{:?}", c.said);
            let s = c.screen(Kind::QuickOrCustom).unwrap();
            let (list, item) = (s.get("LB_DESC").unwrap(), s.get("LB_DESC item").unwrap());
            assert_eq!(w.r32(list + listbox::ITEM_COUNT).unwrap(), 1);
            let items = w.r32(list + listbox::ITEMS).unwrap();
            assert_eq!(w.r32(items).unwrap(), item);
            assert_eq!(w.ri16(list + listbox::SELECTED).unwrap(), 0);
            let shown = w.exo_get(item + tsl_gui::obj::label::TEXT + tsl_gui::obj::text::TEXT).unwrap();
            let want = w.host.talk(strref);
            assert!(!want.is_empty());
            assert_eq!(String::from_utf8_lossy(&shown), String::from_utf8_lossy(&want));
        }
    }
}

/// The class selection's constructor's world for the pin of the viewer's six characters: portraits.2da as the
/// install has it (GetINTEntry answered by tsl-world's reader, a cell it lacks leaving the local), the slots' table as
/// tsl-world's SLOTS, rand the CRT's from a seed; what the standalone flow gives each creature read back (the portrait id
/// through its dispatch table, the appearance at its stats' ).
#[cfg(test)]
mod class_selection_pin {
    use std::collections::HashMap;

    use tsl_net::client::world_host::{Arg, VIRTUAL, WorldHost};
    use tsl_render::chargen_panels::{self as l, callee as c, class_sel as cs};
    use tsl_world::chargen::{Character, Rand, SLOTS, Tables};

    const PANEL: u32 = 0x1000_0000;
    const TABLE: u32 = 0x1100_0000;
    const RAW: u32 = 0x1200_0000;
    /// The k-th creature at CREATURE + k * 0x1000, its stats at STATS + k * 0x1000.
    const CREATURE: u32 = 0x1300_0000;
    const STATS: u32 = 0x1400_0000;

    struct World<'a> {
        tables: &'a Tables,
        rand: Rand,
        made: u32,
        bytes: HashMap<u32, u8>,
        portraits: Vec<u32>,
        appearances: Vec<u16>,
    }

    impl WorldHost for World<'_> {
        fn read(&mut self, at: u32) -> u32 {
            if at == TABLE + 0x24 {
                return self.tables.portraits.as_ref().map_or(0, |t| t.rows() as u32);
            }
            if (CREATURE..CREATURE + 6 * 0x1000).contains(&at) && (at - CREATURE) % 0x1000 == 0x310 {
                return STATS + (at - CREATURE - 0x310);
            }
            u32::from_le_bytes([0, 1, 2, 3].map(|i| self.read_byte(at.wrapping_add(i))))
        }
        fn read_word(&mut self, at: u32) -> u16 {
            u16::from_le_bytes([self.read_byte(at), self.read_byte(at.wrapping_add(1))])
        }
        fn read_byte(&mut self, at: u32) -> u8 {
            if (l::SLOTS..l::SLOTS + 48).contains(&at) {
                let slot = SLOTS[((at - l::SLOTS) / 8) as usize];
                let mut entry = [slot.class, slot.gender, 0, 0, 0, 0, 0, 0];
                entry[2..4].copy_from_slice(&slot.sound_set.to_le_bytes());
                entry[4..8].copy_from_slice(&slot.description.to_le_bytes());
                return entry[((at - l::SLOTS) % 8) as usize];
            }
            self.bytes.get(&at).copied().unwrap_or(0)
        }
        fn write(&mut self, at: u32, value: u32) {
            for (i, b) in value.to_le_bytes().into_iter().enumerate() {
                self.bytes.insert(at.wrapping_add(i as u32), b);
            }
        }
        fn write_word(&mut self, at: u32, value: u16) {
            if (STATS..STATS + 6 * 0x1000).contains(&at) && (at - STATS) % 0x1000 == 0x94 {
                self.appearances.push(value);
            }
            for (i, b) in value.to_le_bytes().into_iter().enumerate() {
                self.bytes.insert(at.wrapping_add(i as u32), b);
            }
        }
        fn write_byte(&mut self, at: u32, value: u8) {
            self.bytes.insert(at, value);
        }
        fn text(&mut self, _: u32) -> Vec<u8> {
            Vec::new()
        }
        fn set_text(&mut self, _: u32, _: &[u8]) {}
        fn call(&mut self, f: u32, _: u32, args: &[Arg]) -> u32 {
            let int = |i: usize| if let Some(Arg::Int(v)) = args.get(i) { *v } else { 0 };
            match f {
                _ if f == c::NEW => RAW,
                _ if f == cs::C2DA_CTOR => TABLE,
                _ if f == cs::CREATURE_CTOR => {
                    self.made += 1;
                    CREATURE + (self.made - 1) * 0x1000
                }
                _ if f == cs::RAND => self.rand.rand() as u32,
                _ if f == VIRTUAL | 0xf4 => {
                    self.portraits.push(int(0));
                    0
                }
                _ => 0,
            }
        }
        fn call_float(&mut self, _: u32, _: u32, _: &[Arg]) -> f32 {
            0.0
        }
        fn call_string(&mut self, _: u32, _: u32, _: &[Arg]) -> (u32, Vec<u8>) {
            (0, Vec::new())
        }
        fn message(&mut self) -> u32 {
            0
        }
        fn call_out(&mut self, f: u32, _: u32, args: &[Arg], local: &mut u32) -> u32 {
            if let (true, Some(Arg::Int(row)), Some(Arg::Text(column))) = (f == cs::GET_INT, args.first(), args.get(1))
                && let Some(v) = self.tables.portrait_int(*row as i32, &String::from_utf8_lossy(column))
            {
                *local = v as u32;
            }
            0
        }
        fn call_resref(&mut self, _: u32, _: u32, _: &[Arg]) -> (u32, [u8; 16]) {
            (0, [0; 16])
        }
        fn loc_text(&mut self, _: &tsl_net::loc::LocWire) -> Vec<u8> {
            Vec::new()
        }
    }

    #[test]
    fn the_class_selections_characters_match_flow() {
        let Some(game) = tsl_render::steam_install() else { return };
        let Ok(w) = crate::gui::Gui::world(&game, None, 1280, 720) else { return };
        let tables = Tables::load(|n| w.host.res.read(n, "2da").ok().flatten()).expect("the tables");
        assert!(tables.portraits.is_some());
        for seed in [1u32, 3, 7, 0x1234, 0xdead_beef, 0x7fff_ffff] {
            let model = Character::class_selection(&tables, &mut Rand(seed));
            let mut world = World { tables: &tables, rand: Rand(seed), made: 0, bytes: HashMap::new(), portraits: Vec::new(), appearances: Vec::new() };
            l::class_selection_ctor(&mut world, PANEL, 0, b"001ebo");
            assert_eq!(model.len(), 6);
            for (k, ch) in model.iter().enumerate() {
                assert_eq!((world.portraits[k], world.appearances[k]), (u32::from(ch.stats.portrait_id), ch.stats.appearance), "seed {seed:#x}, slot {}", k + 1);
            }
        }
    }
}

#[cfg(test)]
mod datapad_tests {
    use super::*;

    /// with the datapad flag: the three controls of datapad_p, the item label hidden and
    /// 32 x 32 scaled, OK shown and Cancel not when it is off, the panel centred; OnPanelAdded
    /// gives the panel `pnl_datapad`.
    #[test]
    fn the_datapad_box_is_built_and_fitted() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("world");
        assert_eq!(DATAPAD_FILL, "pnl_datapad");
        let (panel, ok, cancel) = build_datapad_box(&mut w, b"A line of text.", false).expect("box");
        let shown = |w: &mut MemWorld<ResHost>, c: u32| w.r32(c + control::FLAGS).unwrap() & control::VISIBLE != 0;
        assert!(shown(&mut w, ok));
        assert!(!shown(&mut w, cancel));
        let e = w.rext(panel + tsl_gui::obj::panel::EXTENT).unwrap();
        assert!(e.width > 0 && e.height > 0 && e.width <= 1280 && e.height <= 720, "{e:?}");
        let m = w.manager;
        w.tcall(F_ADD_PANEL, m, &[panel, 1, 1]).unwrap();
        w.reset_scratch();
        datapad_added(&mut w, panel).expect("added");
        // The OK button (its extent is in the panel's own coordinates) sits inside the panel, centred.
        let b = w.rext(ok + control::EXTENT).unwrap();
        assert!(b.left >= 0 && b.left + b.width <= e.width, "{b:?} {e:?}");
        assert!((e.width - (2 * b.left + b.width)).abs() <= 1, "{b:?} {e:?}");
    }
}
