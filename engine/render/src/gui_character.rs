use tsl_gui::mem::MemWorld;
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res};

use crate::gui::ResHost;
use crate::gui_chargen::flow::{self, FlowList, Handlers};
use crate::gui_menu::{self, Act, Ctx, Panel, Rows, Screen, TextBox, by_difference, signed};
use crate::menu_data;
use tsl_render::flow_screens as screens;

/// CSWGuiInGameCharacter's constructor's loads, in order (LBL_ADORN and LBL_MORE aren't in
/// character_p.gui).
const CHARACTER_LOADS: [&str; 57] = [
    "LBL_FORCEMASTERY", "LBL_FORTITUDE", "LBL_REFLEX", "LBL_WILL", "LBL_FORTITUDE_STAT", "LBL_REFLEX_STAT", "LBL_WILL_STAT", "LBL_EXPERIENCE", "LBL_EXPERIENCE_STAT", "LBL_NEXT_LEVEL",
    "LBL_NEEDED_XP", "LBL_DEFENSE_STAT", "LBL_FORCE_STAT", "LBL_VITALITY_STAT", "LBL_DEFENSE", "LBL_FORCE", "LBL_VITALITY", "LBL_STR", "LBL_STRENGTH", "LBL_STR_MOD", "LBL_WIS", "LBL_WISDOM",
    "LBL_WIS_MOD", "LBL_CHA", "LBL_CHARISMA", "LBL_CHA_MOD", "LBL_INT", "LBL_INTELLIGENCE", "LBL_INT_MOD", "LBL_CON", "LBL_CONSTITUTION", "LBL_CON_MOD", "LBL_DEX", "LBL_DEXTERITY", "LBL_DEX_MOD",
    "LBL_3DCHAR", "LBL_BEVEL", "LBL_BEVEL2", "SLD_ALIGN", "LBL_ADORN", "LBL_MORE", "LBL_LIGHT", "LBL_DARK", "BTN_AUTO", "BTN_LEVELUP", "BTN_EXIT", "BTN_3DCHAR", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3",
    "LBL_BAR4", "LBL_BAR5", "LBL_BAR6", "LBL_XP_BACK", "LBL_MORE_BACK", "LBL_TITLE", "LBL_STATSBORDER",
];
/// The ability labels in tsl-rules' Ability order (STR, DEX, CON, INT, WIS, CHA).
const ABILITY_LABELS: [(&str, &str); 6] = [("LBL_STR", "LBL_STR_MOD"), ("LBL_DEX", "LBL_DEX_MOD"), ("LBL_CON", "LBL_CON_MOD"), ("LBL_INT", "LBL_INT_MOD"), ("LBL_WIS", "LBL_WIS_MOD"), ("LBL_CHA", "LBL_CHA_MOD")];
/// The Force mastery feats (0x6c light side, 0x6d dark side) and the strrefs by class group
const LIGHT_MASTERY: u16 = 0x6c;
const DARK_MASTERY: u16 = 0x6d;

/// The text of box: "This will automatically level you up from level <CUSTOM0> to level <CUSTOM1>...".
pub const AUTO_LEVEL_TEXT: u32 = 0x8fcb;

pub struct Character {
    p: Panel,
    shown: Option<(u32, menu_data::Sheet)>,
    /// What LBL_3DCHAR last showed: the member, its alignment, what it wears, and its Undivided tier.
    view: Option<(u32, i32, Vec<u32>, u8)>,
    /// The automatic level up's box the menu puts up.
    message: Option<gui_menu::Message>,
}

const AUTO_LEVEL_CALLBACK: u32 = 0x0085_0010;

impl Character {
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<Character> {
        let loads: Vec<(&str, u32)> = CHARACTER_LOADS.iter().map(|t| (*t, 1)).collect();
        let p = gui_menu::build(w, "character_p", &loads)?;
        if let Some(s) = p.get("SLD_ALIGN") {
            w.tcall(gui_menu::F_SLIDER_SET_MAX, s, &[100])?;
        }
        gui_menu::set_visible(w, &p, "LBL_FORCEMASTERY", false)?;
        w.reset_scratch();
        Ok(Character { p, shown: None, view: None, message: None })
    }

    /// : the vitality, defense, Force (a Jedi's), each ability's score and modifier
    /// coloured by score - base (DEX's by GetDEXMod(1) - GetDEXMod(0) at its base), the saves
    /// the experience and what the next level needs (hidden at the cap), the level-up buttons
    /// (CanLevelUp), the alignment slider (100 - GoodEvil), the Force mastery line.
    fn fill(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let id = cx.member;
        let Some(sheet) = menu_data::sheet(cx.runner, id) else { return Ok(()) };
        let p = &self.p;
        gui_menu::set_text(w, p, "LBL_VITALITY_STAT", format!("{}/{}", sheet.vitality.0, sheet.vitality.1).as_bytes())?;
        gui_menu::set_text(w, p, "LBL_DEFENSE_STAT", sheet.defense.to_string().as_bytes())?;
        gui_menu::set_color(w, p, "LBL_DEFENSE_STAT", gui_menu::NORMAL)?;
        match sheet.force {
            Some((cur, max)) => {
                gui_menu::set_text(w, p, "LBL_FORCE_STAT", format!("{cur}/{max}").as_bytes())?;
                gui_menu::set_visible(w, p, "LBL_FORCE_STAT", true)?;
                gui_menu::set_visible(w, p, "LBL_FORCE", true)?;
            }
            None => {
                gui_menu::set_visible(w, p, "LBL_FORCE_STAT", false)?;
                gui_menu::set_visible(w, p, "LBL_FORCE", false)?;
            }
        }
        for (i, (score_tag, mod_tag)) in ABILITY_LABELS.iter().enumerate() {
            let (score, modifier, base) = sheet.abilities[i];
            gui_menu::set_text(w, p, score_tag, score.to_string().as_bytes())?;
            let (shown_mod, colour_by) = if i == 1 {
                (sheet.dex_mod.0, if score == base { sheet.dex_mod.0 - sheet.dex_mod.1 } else { score - base })
            } else {
                (modifier, score - base)
            };
            gui_menu::set_text(w, p, mod_tag, &signed(shown_mod))?;
            gui_menu::set_color(w, p, score_tag, by_difference(score - base))?;
            gui_menu::set_color(w, p, mod_tag, by_difference(colour_by))?;
        }
        for (tag, v) in [("LBL_FORTITUDE_STAT", sheet.saves[0]), ("LBL_REFLEX_STAT", sheet.saves[1]), ("LBL_WILL_STAT", sheet.saves[2])] {
            gui_menu::set_text(w, p, tag, v.to_string().as_bytes())?;
        }
        gui_menu::set_text(w, p, "LBL_EXPERIENCE_STAT", sheet.experience.to_string().as_bytes())?;
        match sheet.needed {
            Some(n) => {
                gui_menu::set_text(w, p, "LBL_NEEDED_XP", n.to_string().as_bytes())?;
                gui_menu::set_visible(w, p, "LBL_NEEDED_XP", true)?;
                gui_menu::set_visible(w, p, "LBL_NEXT_LEVEL", true)?;
            }
            None => {
                gui_menu::set_visible(w, p, "LBL_NEEDED_XP", false)?;
                gui_menu::set_visible(w, p, "LBL_NEXT_LEVEL", false)?;
            }
        }
        gui_menu::set_visible(w, p, "BTN_LEVELUP", sheet.can_level_up)?;
        gui_menu::set_visible(w, p, "BTN_AUTO", sheet.can_level_up)?;
        if let Some(s) = p.get("SLD_ALIGN") {
            w.tcall(gui_menu::F_SLIDER_SET_CUR, s, &[(100 - sheet.good_evil).clamp(0, 100) as u32])?;
        }
        // The Force mastery line by the mastery feat and the first class's group.
        let feats = menu_data::creature(cx.runner, id).map(|c| c.stats.rules.feats.clone()).unwrap_or_default();
        let class = sheet.classes.first().map_or(0xff, |c| c.0);
        let group = match class {
            3 | 11 | 14 => Some(0),
            4 | 12 | 15 => Some(2),
            5 | 13 | 16 => Some(1),
            _ => None,
        };
        let mastery = if feats.contains(&LIGHT_MASTERY) {
            group.map(|g| 0x1bdf1 + g)
        } else if feats.contains(&DARK_MASTERY) {
            group.map(|g| 0x1bdf4 + g)
        } else {
            None
        };
        let und_tier = tsl_sim::undivided::undivided_tier(&cx.runner.server, id);
        let bal_buff = tsl_sim::undivided::balance_buff_tier(&cx.runner.server, id);
        if let Some(label) = tsl_sim::undivided::balance_mastery_label(
            bal_buff,
            und_tier,
            sheet.good_evil.clamp(0, 100) as u16,
        ) {
            gui_menu::set_text(w, p, "LBL_FORCEMASTERY", label.as_bytes())?;
            gui_menu::set_color(w, p, "LBL_FORCEMASTERY", [0.78, 0.46, 1.0])?;
            gui_menu::set_visible(w, p, "LBL_FORCEMASTERY", true)?;
        } else {
            match mastery {
                Some(strref) => {
                    gui_menu::set_strref(w, p, "LBL_FORCEMASTERY", strref)?;
                    gui_menu::set_color(w, p, "LBL_FORCEMASTERY", gui_menu::NORMAL)?;
                    gui_menu::set_visible(w, p, "LBL_FORCEMASTERY", true)?;
                }
                None => gui_menu::set_visible(w, p, "LBL_FORCEMASTERY", false)?,
            }
        }
        w.reset_scratch();
        // LBL_3DCHAR (a CSWGui3DSceneView): the member in charrec_light, posed by Setup3DScene.
        let wears: Vec<u32> = menu_data::creature(cx.runner, id).map(|c| c.equipment.iter().map(|(_, i)| i.object.id.0).collect()).unwrap_or_default();
        let key = (id, sheet.good_evil, wears, und_tier);
        if self.view.as_ref() != Some(&key) {
            if !cx.tables.views_off
                && let Some(c) = menu_data::creature(cx.runner, id).cloned()
                && let Some(line) = crate::gui_scene::show_member_undivided(w, &self.p, "LBL_3DCHAR", &c, crate::gui_scene::Member::Sheet, und_tier)?
            {
                cx.log.push(format!("character: 3D view of {}: charrec_light (undivided_tier={und_tier}), {line}", gui_menu::member_name(cx.runner, id)));
            }
            self.view = Some(key);
        }
        if self.shown.as_ref().is_none_or(|s| s.0 != id || s.1 != sheet) {
            let a = &sheet.abilities;
            let name = gui_menu::member_name(cx.runner, id);
            cx.log.push(format!(
                "character: {name}: STR {} DEX {} CON {} INT {} WIS {} CHA {}; vitality {}/{}, defense {}, fort {} reflex {} will {}, force {}, xp {} next {}",
                a[0].0,
                a[1].0,
                a[2].0,
                a[3].0,
                a[4].0,
                a[5].0,
                sheet.vitality.0,
                sheet.vitality.1,
                sheet.defense,
                sheet.saves[0],
                sheet.saves[1],
                sheet.saves[2],
                sheet.force.map_or("-".to_string(), |f| format!("{}/{}", f.0, f.1)),
                sheet.experience,
                sheet.needed.map_or("-".to_string(), |n| n.to_string())
            ));
            self.shown = Some((id, sheet));
        }
        Ok(())
    }
}

impl Screen for Character {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.shown = None;
        self.view = None;
        self.fill(w, cx)
    }

    fn update(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.fill(w, cx)
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        match self.p.tag(c).unwrap_or("") {
            "BTN_EXIT" => Ok(Act::Close),
            // : the level up's screens.
            "BTN_LEVELUP" => Ok(Act::LevelUp),
            // (tsl-render sheet_lifted::auto_level_box): the box 0x8fcb with Cancel.
            "BTN_AUTO" => {
                self.auto_level_box(w, cx);
                Ok(Act::Done)
            }
            _ => Ok(Act::Done),
        }
    }

    /// CSWGuiInGameCharacter::virtual method: `0x27` (A / Enter) opens manual Level Up when a level is
    /// available (`BTN_LEVELUP`), and `0x29` (X) opens the Automatic Level Up box (`BTN_AUTO`).
    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        if event == 0x27 && self.shown.as_ref().is_some_and(|(_, s)| s.can_level_up) {
            return Ok(Act::LevelUp);
        }
        if event == 0x29 {
            self.auto_level_box(w, cx);
            return Ok(Act::Done);
        }
        Ok(Act::Pass)
    }

    fn take_message(&mut self) -> Option<gui_menu::Message> {
        self.message.take()
    }

    /// the box's callback: with OK, the automatic level up.
    fn answered(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, token: u32, ok: bool) -> Res<Act> {
        if token != AUTO_LEVEL_CALLBACK || !ok {
            return Ok(Act::Done);
        }
        let id = cx.member;
        let from = tsl_sim::levelup::creature_level(cx.runner, id).unwrap_or(0);
        match tsl_sim::levelup::auto(cx.runner, id, false) {
            Some(Ok(r)) => cx.log.push(format!("character: auto level up from {from} to {:?}: {} levels", tsl_sim::levelup::creature_level(cx.runner, id), r.autos.len())),
            other => cx.log.push(format!("character: auto level up: {other:?}")),
        }
        self.shown = None;
        self.fill(w, cx)?;
        Ok(Act::Done)
    }
}

impl Character {
    fn auto_level_box(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) {
        let id = cx.member;
        let Some((level, next)) = menu_data::auto_level_box(cx.runner, id) else {
            cx.log.push("character: auto level up box: the rules give no level".into());
            return;
        };
        let mut player = cx.player.clone();
        player.custom.insert(0, level.to_string());
        player.custom.insert(1, next.to_string());
        let raw = w.host.talk(AUTO_LEVEL_TEXT);
        let text = menu_data::parsed(&mut w.host, &raw, &player);
        cx.log.push(format!("character: auto level up box (levels {level} to {next}): {}", String::from_utf8_lossy(&text)));
        self.message = Some(gui_menu::Message { text, cancel: true, token: AUTO_LEVEL_CALLBACK });
    }
}

// --- the abilities screen -----------------------------------------------------------------------------

const ABILITIES_LOADS: [&str; 23] = [
    "LB_DESC", "LB_ABILITY", "LBL_BONUS", "LBL_BONUSVAL", "LBL_SKILLRANK", "LBL_RANKVAL", "LBL_TOTAL", "LBL_TOTALVAL", "LBL_NAME", "LBL_INFOBG", "BTN_FEATS", "BTN_POWERS", "BTN_SKILLS", "BTN_EXIT",
    "LBL_BAR1", "LBL_BAR2", "LBL_BAR3", "LBL_BAR4", "LBL_BAR5", "LBL_BAR6", "LBL_FILTER", "LBL_ABILITIES", "LB_DESC_FEATS",
];

/// The pane: 0 skills, 1 powers, 2 feats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pane {
    Skills,
    Powers,
    Feats,
}

impl Pane {
    fn byte(self) -> u8 {
        match self {
            Pane::Skills => 0,
            Pane::Powers => 1,
            Pane::Feats => 2,
        }
    }

    /// A pane byte the handlers wrote; another value keeps the pane.
    fn of(byte: u8, or: Pane) -> Pane {
        match byte {
            0 => Pane::Skills,
            1 => Pane::Powers,
            2 => Pane::Feats,
            _ => or,
        }
    }
}

/// A row of the pane: its name, its description, and for a skill (rank, total).
#[derive(Clone)]
struct Entry {
    name: Vec<u8>,
    description: Vec<u8>,
    ranks: Option<(i32, i32)>,
    /// The skills pane's row: the skill's Icon and the name's strref.
    row: Option<crate::gui_skillinfo::Row>,
    /// A power's labels.
    power: Option<tsl_render::abilities_text::PowerInfo>,
}

pub struct Abilities {
    p: Panel,
    rows: Rows,
    desc: TextBox,
    desc_feats: TextBox,
    pane: Pane,
    entries: Vec<Entry>,
    shown: Option<(u32, Pane)>,
    /// The skills pane's ten CSWGuiInGameSkillEntry controls (the ctor's `param_1[0x1d..]`, 0x328 bytes
    /// each), made like LB_ABILITY's PROTOITEM.
    skill_rows: Vec<u32>,
    /// Whether the skills pane's entries are the list's items now.
    skill_list: bool,
    powers_flow: FlowList,
    feats_flow: FlowList,
    chart_entries: Vec<(Pane, u32, Entry)>,
    /// BTN_POWERS' flags word as the member set leaves it.
    powers_flags: u32,
    /// The rules' tables and spells.2da the charts are made from (loaded once).
    rules: Option<(tsl_world::chargen::Tables, Vec<tsl_world::rules_load::Spell>)>,
}

impl Abilities {
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<Abilities> {
        let loads: Vec<(&str, u32)> = ABILITIES_LOADS.iter().map(|t| (*t, 1)).collect();
        let p = gui_menu::build(w, "abilities_p", &loads)?;
        let list = p.get("LB_ABILITY").unwrap_or(0);
        let rows = Rows::new(w, list, Class::LabelHilight, 0);
        let desc = TextBox::new(w, p.get("LB_DESC").unwrap_or(0))?;
        let desc_feats = TextBox::new(w, p.get("LB_DESC_FEATS").unwrap_or(0))?;
        if list != 0 {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, p.panel, &[list, 0])?;
            // The constructor: the list's dispatch table
            // SetSelectOnLeftClick, with 1: a press selects the row under the mouse and fires 0x1f8.
            w.vcall(list, 0xa4, &[1])?;
        }
        // The skills pane's entries (at most ten: `min(count, 10)` in ), initialized from the
        // list's PROTOITEM as the feats pop-up's are.
        let mut skill_rows = Vec::new();
        if list != 0 {
            let proto = w.r32(list + tsl_gui::obj::listbox::PROTO)?;
            let width = w.ri32(list + tsl_gui::obj::listbox::INNER_WIDTH)? - 2 * i32::from(w.r8(list + tsl_gui::obj::listbox::PADDING)?);
            let vt = crate::gui_skillinfo::entry_vtable(w)?;
            for _ in 0..10 {
                let e = crate::gui_skillinfo::new_entry(w, vt)?;
                w.vcall(e, 0xa8, &[proto + tsl_gui::obj::label::TEXT, proto + tsl_gui::obj::label::BORDER, proto + tsl_gui::obj::label::HILIGHT, width as u32])?;
                skill_rows.push(e);
            }
        }
        w.reset_scratch();
        Ok(Abilities {
            p,
            rows,
            desc,
            desc_feats,
            pane: Pane::Skills,
            entries: Vec::new(),
            shown: None,
            skill_rows,
            skill_list: false,
            powers_flow: FlowList::default(),
            feats_flow: FlowList::default(),
            chart_entries: Vec::new(),
            powers_flags: 0,
            rules: None,
        })
    }

    /// The skills pane's rows: the eight skills (skills.2da) with GetSkillRank's base and total.
    fn skill_entries(&self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Vec<Entry> {
        let id = cx.member;
        let host = &w.host;
        let talk = |t: &mut menu_data::Tables, table: &str, row: i32, column: &str| -> Vec<u8> {
            t.int(host, table, row, column).filter(|&s| s >= 0).map(|s| host.talk(s as u32)).unwrap_or_default()
        };
        let n = cx.tables.rows(host, "skills").clamp(0, 10) as u8;
        let ranks = menu_data::skill_ranks(cx.runner, id, n);
        (0..n)
            .map(|s| {
                let strref = cx.tables.int(host, "skills", s as i32, "name").filter(|&x| x >= 0);
                let icon = String::from_utf8_lossy(&cx.tables.string(host, "skills", s as i32, "icon")).to_ascii_lowercase();
                Entry {
                    name: talk(cx.tables, "skills", s as i32, "name"),
                    description: talk(cx.tables, "skills", s as i32, "description"),
                    ranks: ranks.get(s as usize).copied(),
                    row: Some(crate::gui_skillinfo::Row { icon: if icon.is_empty() { "inone".to_string() } else { icon }, strref: strref.map_or(0, |x| x as u32) }),
                    power: None,
                }
            })
            .collect()
    }

    /// A power cell's labels: the spell's name and description, its cost (ForcePoints) and what this
    /// creature pays (forceadjust.2da's GoodCost or EvilCost by the alignment's tens, the charisma, the
    /// area's alignment zone at the creature's place, the active form); a secret power it does not know shows dashes.
    fn power_entry(w: &mut MemWorld<ResHost>, cx: &mut Ctx, sp: i32, knows: bool) -> Entry {
        let id = cx.member;
        let host = &w.host;
        let talk = |t: &mut menu_data::Tables, row: i32, column: &str| -> Vec<u8> { t.int(host, "spells", row, column).filter(|&s| s >= 0).map(|s| host.talk(s as u32)).unwrap_or_default() };
        let (alignment, form) = menu_data::creature(cx.runner, id).map_or((50, 0), |c| (c.stats.good_evil, c.current_form as i32));
        let charisma = menu_data::sheet(cx.runner, id).map_or(0, |s| s.abilities[5].1 as i8);
        let zone = menu_data::alignment_zone(cx.runner, id);
        let adjust: Vec<(Option<f32>, Option<f32>)> = (0..=10)
            .map(|row| {
                let t = cx.tables.get(host, "forceadjust");
                let cell = |col: &[u8]| t.and_then(|t| Some(t.float_entry(row, col)).filter(|e| e.1).map(|e| e.0));
                (cell(b"goodcost"), cell(b"evilcost"))
            })
            .collect();
        let multiplier = |row: i32, light: bool| adjust.get(row as usize).and_then(|a| if light { a.0 } else { a.1 });
        let name = cx.tables.int(host, "spells", sp, "name").filter(|&x| x >= 0).unwrap_or(0) as u32;
        let desc = cx.tables.int(host, "spells", sp, "spelldesc").filter(|&x| x >= 0).unwrap_or(0) as u32;
        let base = cx.tables.int(host, "spells", sp, "forcepoints").unwrap_or(0) as u8;
        let side = cx.tables.string(host, "spells", sp, "goodevil").first().copied().unwrap_or(0);
        let cost = tsl_render::abilities_text::force_cost(base, side, alignment, &multiplier, zone, form, charisma);
        let info = tsl_render::abilities_text::power_info(sp, base, name, desc, cost, knows);
        let (name, description) = if knows || !tsl_render::abilities_text::is_secret_power(sp) {
            (talk(cx.tables, sp, "name"), talk(cx.tables, sp, "spelldesc"))
        } else {
            (host.talk(info.name), host.talk(info.description))
        };
        Entry { name, description, ranks: None, row: None, power: Some(info) }
    }

    /// The rules' tables and spells, loaded once.
    fn rules(&mut self, w: &mut MemWorld<ResHost>) -> Option<&(tsl_world::chargen::Tables, Vec<tsl_world::rules_load::Spell>)> {
        if self.rules.is_none() {
            let tables = tsl_world::chargen::Tables::load(|name| w.host.res.read(name, "2da").ok().flatten()).ok()?;
            let spells = tsl_world::rules_load::load_spells(&mut tsl_world::rules_load::Files(|n: &str| w.host.res.read(n, "2da").ok().flatten())).unwrap_or_default();
            self.rules = Some((tables, spells));
        }
        self.rules.as_ref()
    }

    /// The rows or CreatePowerChart(stats, 0) make for the member, each cell's icon with them, and what each
    /// cell shows.
    fn chart_rows(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, powers: bool) -> Vec<([u32; 3], [Vec<u8>; 3])> {
        use tsl_render::flow_chart::NO_FEAT;
        let Some(creature) = menu_data::creature(cx.runner, cx.member).cloned() else { return Vec::new() };
        if self.rules(w).is_none() {
            return Vec::new();
        }
        let Some((t, spells)) = self.rules.take() else { return Vec::new() };
        let lower = |icon: &[u8]| icon[..icon.iter().position(|&b| b == 0).unwrap_or(icon.len())].to_ascii_lowercase();
        let mut out = Vec::new();
        if powers {
            let stats = tsl_world::chargen::levelup::stats_of(&t, &creature, 0, 0, 0);
            for (row, secret) in tsl_world::chargen::levelup::abilities_power_chart(&stats, &spells, creature.player_created != 0) {
                let ids = row.map(|sp| if sp < 0 { NO_FEAT } else { sp as u32 });
                // : "ip_secret" in every cell of a secret row, else the spell's IconResRef (none for -1).
                let icons = row.map(|sp| if secret { b"ip_secret".to_vec() } else { spells.get(sp.max(0) as usize).filter(|_| sp >= 0).map(|s| lower(&s.icon)).unwrap_or_default() });
                for &sp in row.iter().filter(|&&sp| sp >= 0) {
                    if !self.chart_entries.iter().any(|e| e.0 == Pane::Powers && e.1 == sp as u32) {
                        let entry = Abilities::power_entry(w, cx, sp, stats.knows(sp));
                        self.chart_entries.push((Pane::Powers, sp as u32, entry));
                    }
                }
                out.push((ids, icons));
            }
        } else {
            // (flow_screens.rs `feat_rows`) over the creature's feats, the rules' records and its last class.
            let had: Vec<u16> = creature.stats.rules.feats.clone();
            let r = &creature.stats.rules;
            let last = if r.class_count == 0 { 0xff } else { r.classes.get(r.class_count as usize - 1).map_or(0xff, |c| c.class) };
            let mut host = FeatRows { t: &t, had: &had, rows: Vec::new() };
            tsl_render::flow_screens::feat_rows(&mut host, last);
            let host_talk = |s: u32| w.host.talk(s);
            for ids in host.rows {
                let icons = ids.map(|f| if f == NO_FEAT { Vec::new() } else { t.feat(f as u16).map(|r| lower(&r.icon)).unwrap_or_default() });
                for &f in ids.iter().filter(|&&f| f != NO_FEAT) {
                    if let Some(rec) = t.feat(f as u16)
                        && !self.chart_entries.iter().any(|e| e.0 == Pane::Feats && e.1 == f)
                    {
                        let entry = Entry { name: host_talk(rec.name as u32), description: host_talk(rec.description as u32), ranks: None, row: None, power: None };
                        self.chart_entries.push((Pane::Feats, f, entry));
                    }
                }
                out.push((ids, icons));
            }
        }
        self.rules = Some((t, spells));
        out
    }

    /// The standalone handlers over this screen (flow_screens.rs): its two charts, LB_ABILITY, the pane and the member.
    fn run(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, rows: Vec<([u32; 3], [Vec<u8>; 3])>, f: impl FnOnce(&mut Handlers)) -> Vec<(u32, Vec<u32>)> {
        let list = self.rows.list;
        let last_class = menu_data::creature(cx.runner, cx.member).map_or(0xff, |c| {
            let r = &c.stats.rules;
            if r.class_count == 0 { 0xff } else { r.classes.get(r.class_count as usize - 1).map_or(0xff, |k| k.class) }
        });
        let pane = self.pane.byte();
        let has_powers = Abilities::has_powers(cx);
        let mut h = Handlers {
            w,
            charts: vec![(screens::ABILITY_POWERS, &mut self.powers_flow), (screens::ABILITY_FEATS, &mut self.feats_flow)],
            list,
            list_at: screens::ABILITY_LIST,
            pane,
            member: true,
            last_class,
            powers_flags: self.powers_flags,
            selected_item: None,
            rows,
            answers: vec![(screens::fun::HAS_POWERS, u32::from(has_powers)), (screens::fun::MENU_CLOSE, 1)],
            words: Vec::new(),
            state: 0,
            spell: (0, 0),
            then: Vec::new(),
        };
        f(&mut h);
        let (then, pane, flags) = (std::mem::take(&mut h.then), h.pane, h.powers_flags);
        self.pane = Pane::of(pane, self.pane);
        self.powers_flags = flags;
        then
    }

    fn member_set(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.chart_entries.clear();
        let then = self.run(w, cx, Vec::new(), |h| screens::abilities_member(h, flow::MEMBER));
        for (function, _) in then {
            match function {
                screens::fun::LIST_CLEAR => {
                    w.tcall(gui_menu::F_LB_CLEAR, self.rows.list, &[])?;
                    w.reset_scratch();
                }
                screens::fun::FEATS_CHART | screens::fun::POWERS_CHART => {
                    let powers = function == screens::fun::POWERS_CHART;
                    let rows = self.chart_rows(w, cx, powers);
                    let n = rows.len();
                    self.run(w, cx, rows, |h| screens::abilities_chart(h, powers));
                    cx.log.push(format!("abilities: the {} chart: {n} rows (FUN_008a{})", if powers { "powers" } else { "feats" }, if powers { "4830" } else { "47c0" }));
                }
                screens::fun::FILL_PANE => self.fill(w, cx)?,
                _ => {}
            }
        }
        gui_menu::set_visible(w, &self.p, "BTN_POWERS", self.powers_flags & 2 != 0)?;
        Ok(())
    }

    /// The pane's chart (None on the skills pane).
    fn flow(&self) -> Option<&FlowList> {
        match self.pane {
            Pane::Powers => Some(&self.powers_flow),
            Pane::Feats => Some(&self.feats_flow),
            Pane::Skills => None,
        }
    }

    /// : the pane's buttons coloured (the chosen one highlighted), the rank labels shown for skills, the
    /// rows (the skill entries, or the pane's chart's rows), the selection and what it shows.
    fn fill(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        for (tag, pane) in [("BTN_SKILLS", Pane::Skills), ("BTN_FEATS", Pane::Feats), ("BTN_POWERS", Pane::Powers)] {
            gui_menu::set_color(w, &self.p, tag, if pane == self.pane { gui_menu::HIGHLIGHT } else { gui_menu::NORMAL })?;
        }
        // : the skills and powers panes show the labels and LB_DESC (the description's list box), the feats
        // pane only LB_DESC_FEATS. The skills pane's captions are the rank, bonus and total (0x62b, 0x7d81, 0xa3b0), the
        // powers' the cost and what it comes to (0x9317, 0xa3b1) with the other labels cleared for the power's own.
        let skills = self.pane == Pane::Skills;
        let feats = self.pane == Pane::Feats;
        for t in ["LBL_BONUS", "LBL_BONUSVAL", "LBL_SKILLRANK", "LBL_RANKVAL", "LBL_TOTAL", "LBL_TOTALVAL", "LBL_INFOBG", "LB_DESC"] {
            gui_menu::set_visible(w, &self.p, t, !feats)?;
        }
        gui_menu::set_visible(w, &self.p, "LB_DESC_FEATS", feats)?;
        if skills {
            gui_menu::set_strref(w, &self.p, "LBL_SKILLRANK", 0x62b)?;
            gui_menu::set_strref(w, &self.p, "LBL_BONUS", 0x7d81)?;
            gui_menu::set_strref(w, &self.p, "LBL_TOTAL", 0xa3b0)?;
        } else if self.pane == Pane::Powers {
            for t in ["LBL_BONUS", "LBL_BONUSVAL", "LBL_RANKVAL", "LBL_TOTALVAL"] {
                gui_menu::set_text(w, &self.p, t, b"")?;
            }
            gui_menu::set_strref(w, &self.p, "LBL_SKILLRANK", 0x9317)?;
            gui_menu::set_strref(w, &self.p, "LBL_TOTAL", 0xa3b1)?;
        }
        let list = self.rows.list;
        let listed: Vec<String> = if skills {
            self.entries = self.skill_entries(w, cx);
            if !self.skill_rows.is_empty() {
                w.tcall(gui_menu::F_LB_CLEAR, list, &[])?;
                let n = self.entries.len().min(self.skill_rows.len());
                for (e, entry) in self.skill_rows.iter().zip(&self.entries) {
                    if let Some(row) = &entry.row {
                        crate::gui_skillinfo::fill(w, *e, row)?;
                    }
                }
                gui_menu::set_items(w, list, &self.skill_rows[..n])?;
                self.skill_list = true;
            } else {
                let names: Vec<Vec<u8>> = self.entries.iter().map(|e| e.name.clone()).collect();
                self.rows.set(w, &names)?;
                self.skill_list = false;
            }
            if !self.entries.is_empty() {
                gui_menu::select(w, list, 0)?;
            }
            self.describe(w, 0)?;
            self
                .entries
                .iter()
                .map(|e| match e.ranks {
                    Some((base, total)) => format!("{} {base}/{total}", String::from_utf8_lossy(&e.name)),
                    None => String::from_utf8_lossy(&e.name).into_owned(),
                })
                .collect()
        } else {
            self.skill_list = false;
            let flow = self.flow().cloned().unwrap_or_default();
            w.tcall(gui_menu::F_LB_CLEAR, list, &[])?;
            gui_menu::set_items(w, list, &flow.items)?;
            if !flow.items.is_empty() {
                gui_menu::select(w, list, flow.chart.row as i32)?;
            }
            let selected = flow.chart.selected();
            self.describe_id(w, selected & 0xffff)?;
            let pane = self.pane;
            (0..flow.chart.rows.len())
                .map(|r| {
                    let ids = flow.ids(r).unwrap_or([tsl_render::flow_chart::NO_FEAT; 3]);
                    ids.iter()
                        .filter(|&&id| id != tsl_render::flow_chart::NO_FEAT)
                        .map(|&id| self.chart_entries.iter().find(|e| e.0 == pane && e.1 == id).map_or(format!("{id}"), |e| String::from_utf8_lossy(&e.2.name).into_owned()))
                        .collect::<Vec<_>>()
                        .join(" > ")
                })
                .collect()
        };
        let key = (cx.member, self.pane);
        if self.shown != Some(key) {
            let name = gui_menu::member_name(cx.runner, cx.member);
            cx.log.push(format!("abilities: {name} {:?}: {}", self.pane, listed.join(" | ")));
            self.shown = Some(key);
        }
        Ok(())
    }

    /// The labels of an entry: its name in LBL_NAME, its description, a skill's rank, a power's cost.
    fn show_entry(&mut self, w: &mut MemWorld<ResHost>, e: Option<Entry>) -> Res<()> {
        let feats = self.pane == Pane::Feats;
        let Some(e) = e else {
            gui_menu::set_text(w, &self.p, "LBL_NAME", b"")?;
            self.desc.set(w, b"")?;
            return self.desc_feats.set(w, b"");
        };
        gui_menu::set_text(w, &self.p, "LBL_NAME", &e.name)?;
        if let Some((base, total)) = e.ranks {
            // : the rank as it is, the bonus with its sign in its colour, the total.
            let (rank, bonus, sum) = tsl_render::abilities_text::skill_info(base, total - base);
            gui_menu::set_text(w, &self.p, "LBL_RANKVAL", &rank)?;
            gui_menu::set_text(w, &self.p, "LBL_BONUSVAL", &bonus.text)?;
            if let Some(c) = bonus.colour {
                gui_menu::set_color(w, &self.p, "LBL_BONUSVAL", c)?;
            }
            gui_menu::set_text(w, &self.p, "LBL_TOTALVAL", &sum)?;
        }
        if let Some(p) = e.power {
            // : LBL_BONUS the 0xbb10 text, the adjustment coloured, the cost and the total.
            if let Some(b) = p.bonus_label {
                gui_menu::set_strref(w, &self.p, "LBL_BONUS", b)?;
            }
            gui_menu::set_text(w, &self.p, "LBL_BONUSVAL", &p.bonus.text)?;
            if let Some(c) = p.bonus.colour {
                gui_menu::set_color(w, &self.p, "LBL_BONUSVAL", c)?;
            }
            gui_menu::set_text(w, &self.p, "LBL_RANKVAL", &p.rank)?;
            gui_menu::set_text(w, &self.p, "LBL_TOTALVAL", &p.total)?;
        }
        // The description sits in LB_DESC for the skills and powers, in LB_DESC_FEATS for the feats.
        if feats { self.desc_feats.set(w, &e.description) } else { self.desc.set(w, &e.description) }
    }

    /// The skills pane's row `index`.
    fn describe(&mut self, w: &mut MemWorld<ResHost>, index: usize) -> Res<()> {
        let e = self.entries.get(index).cloned();
        self.show_entry(w, e)
    }

    /// A chart cell's labels on the powers or feats pane.
    fn describe_id(&mut self, w: &mut MemWorld<ResHost>, id: u32) -> Res<()> {
        let pane = self.pane;
        let e = self.chart_entries.iter().find(|e| e.0 == pane && e.1 & 0xffff == id).map(|e| e.2.clone());
        self.show_entry(w, e)
    }

    /// The row a control is: a skill entry while the skills pane is up, else a plain row (no row on the charts' panes:
    /// their rows go through LB_ABILITY's press).
    fn row_of(&self, c: u32) -> Option<usize> {
        match self.pane {
            Pane::Skills if self.skill_list => self.skill_rows.iter().position(|&e| e == c).filter(|&i| i < self.entries.len()),
            Pane::Skills => self.rows.index_of(c),
            _ => None,
        }
    }

    /// : the member's last class is a Jedi class (CSWClass::IsJedi): only then the powers
    /// pane exists.
    fn has_powers(cx: &Ctx) -> bool {
        menu_data::creature(cx.runner, cx.member).is_some_and(|c| {
            let r = &c.stats.rules;
            r.class_count > 0 && tsl_rules::tables::is_jedi(r.classes[(r.class_count as usize - 1).min(r.classes.len() - 1)].class as i32)
        })
    }

    fn set_pane(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, pane: Pane) -> Res<()> {
        self.pane = pane;
        self.fill(w, cx)
    }

    /// What the handlers called that the screen runs (the sounds, the pane's fill, the labels, the list following the
    /// chart's row, the description list's scroll); `Some(act)` for what the menu does (its close, the next member).
    fn apply(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, then: Vec<(u32, Vec<u32>)>) -> Res<Option<Act>> {
        use screens::fun as f;
        let mut act = None;
        // The next living member (0x2a, 0xce) is the menu's (its sound, ChangeCharacterToNextLivingPartyMember, the screen's
        // member set again through member_changed).
        let next = then.iter().any(|t| t.0 == f::NEXT_MEMBER);
        for (function, args) in then {
            let a = |i: usize| args.get(i).copied().unwrap_or(0);
            match function {
                f::PLAY_GUI_SOUND if !next => {
                    let m = w.manager;
                    w.tcall(f::PLAY_GUI_SOUND, m, &[a(0)])?;
                    w.reset_scratch();
                }
                f::NEXT_MEMBER => act = Some(Act::NextLiving),
                // The close keys' : the menu's own close.
                f::MENU_CLOSE => act = Some(Act::Pass),
                f::FILL_PANE => self.fill(w, cx)?,
                f::POWER_INFO | f::FEAT_INFO => self.describe_id(w, a(0) & 0xffff)?,
                flow::VTABLE_3C => cx.log.push(format!("abilities: event {:#x} to LB_DESC (its virtual method): the box shows it whole", a(0))),
                f::PANEL_INPUT if act.is_none() => {
                    // The panel's HandleInputEvent to the active control, LB_ABILITY: on the charts' panes its selection
                    // follows the chart's row; on the skills pane the list's own up and down, then the row described.
                    match self.flow().cloned() {
                        Some(flow) if matches!(a(0), 0x31 | 0x32 | 0x3d | 0x3e) && a(1) != 0 => {
                            if !flow.items.is_empty() {
                                gui_menu::select(w, self.rows.list, flow.chart.row as i32)?;
                            }
                        }
                        None if matches!(a(0), gui_menu::EV_UP | gui_menu::EV_DOWN) && a(1) != 0 => {
                            w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, self.p.panel, &[a(0), 1])?;
                            w.reset_scratch();
                            if let Some((i, _)) = gui_menu::selected(w, self.rows.list)? {
                                self.describe(w, i)?;
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        Ok(act)
    }
}

/// host over the rules' feat records, the creature's feats and its last class's feat table.
struct FeatRows<'a> {
    t: &'a tsl_world::chargen::Tables,
    had: &'a [u16],
    rows: Vec<[u32; 3]>,
}

impl tsl_render::flow_screens::RowsHost for FeatRows<'_> {
    fn list_new(&mut self) {}
    fn clear_rows(&mut self) {
        self.rows.clear();
    }
    fn tiers(&mut self) -> Vec<u16> {
        tsl_world::chargen::tiered_feats(self.t)
    }
    fn feat(&mut self, feat: u16) -> Option<[u16; 2]> {
        self.t.feat(feat).map(|f| f.prereqs)
    }
    fn has_feat(&mut self, feat: u16) -> bool {
        self.had.contains(&feat)
    }
    fn class_feat(&mut self, class: u8, feat: u16) -> bool {
        // : the feat in the class's feat table, when the rules have the feat.
        self.t.feat(feat).is_some() && self.t.class(class).and_then(|c| c.feats.as_ref()).is_some_and(|(_, list)| list.iter().any(|f| f.feat == feat))
    }
    fn add_row(&mut self, feats: [u32; 3]) {
        self.rows.push(feats);
    }
    fn free(&mut self) {}
}

impl Screen for Abilities {
    fn panel(&self) -> &Panel {
        &self.p
    }

    /// virtual method: the client party's character made the screen's member (GetSWParty, GetCharacter(0)
    /// the in-game GUI's refresh makes the same three calls).
    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.shown = None;
        self.member_set(w, cx)
    }

    /// virtual method: the pane cycle (0x29), the next member (0x2a, 0xce)
    /// the charts' arrows (0x2f-0x32, 0x3d-0x40; the menu's left and right, 0x33 and 0x34, are the screens' 0x2f and
    /// 0x30), the description's scroll (0x39, 0x3a), the close keys (the menu's).
    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        let event = match event {
            gui_menu::EV_LEFT => 0x2f,
            gui_menu::EV_RIGHT => 0x30,
            e => e,
        };
        let then = self.run(w, cx, Vec::new(), |h| screens::abilities_input(h, event, 1));
        // An event the handler's switch has no case for reaches only the panel's HandleInputEvent: the menu's (accept to the
        // active control among it); the skills pane's up and down are the list's, then its row described.
        let only_panel = then.iter().all(|t| t.0 == screens::fun::PANEL_INPUT || t.0 == screens::fun::IN_GAME_GUI);
        if only_panel && !(self.pane == Pane::Skills && matches!(event, gui_menu::EV_UP | gui_menu::EV_DOWN)) {
            return Ok(Act::Pass);
        }
        Ok(self.apply(w, cx, then)?.unwrap_or(Act::Done))
    }

    /// LB_ABILITY's press: on
    /// the charts' panes the cell under the press selected and shown.
    fn pressed(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<()> {
        if c != self.rows.list || self.pane == Pane::Skills {
            return Ok(());
        }
        let then = self.run(w, cx, Vec::new(), |h| screens::abilities_pressed(h));
        let shown: Vec<u32> = then.iter().filter(|t| matches!(t.0, screens::fun::POWER_INFO | screens::fun::FEAT_INFO)).map(|t| t.1[0]).collect();
        cx.log.push(format!("abilities: press on LB_ABILITY ({:?} pane): shows {shown:x?}", self.pane));
        self.apply(w, cx, then)?;
        Ok(())
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        match self.p.tag(c).unwrap_or("") {
            "BTN_EXIT" => return Ok(Act::Close),
            "BTN_SKILLS" => self.set_pane(w, cx, Pane::Skills)?,
            "BTN_POWERS" => self.set_pane(w, cx, Pane::Powers)?,
            "BTN_FEATS" => self.set_pane(w, cx, Pane::Feats)?,
            _ => {
                if let Some(i) = self.row_of(c) {
                    gui_menu::select(w, self.rows.list, i as i32)?;
                    self.describe(w, i)?;
                }
            }
        }
        Ok(Act::Done)
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut Ctx, c: u32) -> Res<()> {
        if let Some(i) = self.row_of(c) {
            self.describe(w, i)?;
        }
        Ok(())
    }

    /// The pane's chart drawn from its blocks over LB_ABILITY (CSWGuiSkillFlow::Draw of the list's items).
    fn overlay(&self, w: &mut MemWorld<ResHost>) -> Vec<tsl_gui::mem::Draw> {
        match self.flow() {
            Some(f) if w.r32(self.p.panel + tsl_gui::obj::panel::FLAGS).is_ok_and(|x| x & tsl_gui::obj::panel::DRAWN != 0) => {
                let p = w.rext(self.p.panel + tsl_gui::obj::panel::EXTENT).map_or((0, 0), |e| (e.left, e.top));
                f.draw_at(w, self.rows.list, p)
            }
            _ => Vec::new(),
        }
    }

    /// virtual method: LB_ABILITY emptied, the charts' rows deleted.
    fn closed(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let then = self.run(w, cx, Vec::new(), |h| screens::abilities_removed(h));
        for (function, args) in then {
            if function == screens::fun::LIST_CLEAR {
                w.tcall(gui_menu::F_LB_CLEAR, self.rows.list, &[])?;
                w.reset_scratch();
            }
            let _ = args;
        }
        self.powers_flow = FlowList::default();
        self.feats_flow = FlowList::default();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::gui::ResHost;
    use crate::gui_menu::tests::{log, setup_at};
    use crate::gui_menu::{EV_NEXT_MEMBER, ScreenId};
    use tsl_gui::mem::MemWorld;
    use tsl_gui::world::Mem;

    /// and over 301NAR-party's Exile: the skills pane shows the rank as a plain
    /// number and the bonus with its sign; the powers pane the cost captions (0x9317, 0xa3b1), the first power's own cost
    /// as RANKVAL, the adjustment (+, - or none) as BONUSVAL and their sum as TOTALVAL, the description in LB_DESC; the
    /// feats pane hides the labels and LB_DESC, shows LB_DESC_FEATS.
    #[test]
    fn the_panes_write_their_labels() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Abilities)).expect("open");
        let text = |w: &mut MemWorld<ResHost>, menu: &crate::gui_menu::InGameMenu, tag: &str| -> String {
            let (class, c) = menu.controls().iter().find(|t| t.0 == tag).map(|t| (t.1, t.2)).unwrap_or_else(|| panic!("no {tag}"));
            crate::gui_menu::text_of(w, class, c)
        };
        let visible = |w: &mut MemWorld<ResHost>, menu: &crate::gui_menu::InGameMenu, tag: &str| -> bool {
            let c = menu.controls().iter().find(|t| t.0 == tag).map(|t| t.2).unwrap_or_else(|| panic!("no {tag}"));
            w.r32(c + tsl_gui::obj::control::FLAGS).expect("flags") & tsl_gui::obj::control::VISIBLE != 0
        };
        // The skills pane: the rank a plain number, the bonus with a plus above zero, the total their sum.
        let rank: i32 = text(&mut w, &menu, "LBL_RANKVAL").parse().expect("a plain number");
        let bonus = text(&mut w, &menu, "LBL_BONUSVAL");
        let total: i32 = text(&mut w, &menu, "LBL_TOTALVAL").parse().expect("a number");
        let b: i32 = bonus.trim_start_matches('+').parse().expect("the bonus");
        assert_eq!(rank + b, total);
        assert_eq!(bonus.starts_with('+'), b > 0, "{bonus}");
        assert!(visible(&mut w, &menu, "LBL_RANKVAL") && visible(&mut w, &menu, "LB_DESC") && !visible(&mut w, &menu, "LB_DESC_FEATS"));
        // The powers pane (the Exile is a Jedi): behind BTN_POWERS, behind BTN_FEATS and
        // behind BTN_SKILLS set the pane and refill, as the 0x29 key's cycle does.
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_POWERS").expect("click"));
        assert!(visible(&mut w, &menu, "LBL_RANKVAL") && !visible(&mut w, &menu, "LB_DESC_FEATS"));
        let by_button = text(&mut w, &menu, "LBL_SKILLRANK");
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_SKILLS").expect("click"));
        assert_eq!(text(&mut w, &menu, "LBL_SKILLRANK").as_bytes(), w.host.talk(0x62b).as_slice());
        menu.input(&mut w, &mut r, &player, 0x29).expect("pane");
        assert_eq!(text(&mut w, &menu, "LBL_SKILLRANK"), by_button);
        assert!(visible(&mut w, &menu, "LBL_RANKVAL") && visible(&mut w, &menu, "LB_DESC") && !visible(&mut w, &menu, "LB_DESC_FEATS"));
        let caption = text(&mut w, &menu, "LBL_SKILLRANK");
        assert_eq!(caption.as_bytes(), w.host.talk(0x9317).as_slice());
        assert_eq!(text(&mut w, &menu, "LBL_TOTAL").as_bytes(), w.host.talk(0xa3b1).as_slice());
        assert_eq!(text(&mut w, &menu, "LBL_BONUS").as_bytes(), w.host.talk(0xbb10).as_slice());
        let cost: i32 = text(&mut w, &menu, "LBL_RANKVAL").parse().expect("the spell's cost");
        let paid: i32 = text(&mut w, &menu, "LBL_TOTALVAL").parse().expect("what it costs");
        let adjustment = text(&mut w, &menu, "LBL_BONUSVAL");
        assert_eq!(paid - cost, adjustment.trim_start_matches('+').parse::<i32>().expect("the adjustment"), "{adjustment}");
        assert_eq!(adjustment.starts_with('+'), paid > cost);
        menu.input(&mut w, &mut r, &player, 0x29).expect("pane");
        assert!(!visible(&mut w, &menu, "LBL_RANKVAL") && !visible(&mut w, &menu, "LB_DESC") && visible(&mut w, &menu, "LB_DESC_FEATS"));
        let had = crate::menu_data::creature(&r, r.server.party.creatures[0]).map(|c| c.stats.rules.feats.clone()).expect("the feats");
        let t = tsl_world::chargen::Tables::load(|name| w.host.res.read(name, "2da").ok().flatten()).expect("the tables");
        let first = tsl_world::chargen::tiered_feats(&t).into_iter().find(|&f| had.contains(&f) && t.feat(f).is_some_and(|r| r.prereqs[0] == 0xffff)).expect("a feat of the first tier");
        let table = w.host.res.read("feat", "2da").ok().flatten().and_then(|b| tsl_world::c2da::C2da::load(&b).ok()).expect("feat.2da");
        let strref = table.int_entry(first as i32, b"name").0.expect("the name");
        assert_eq!(text(&mut w, &menu, "LBL_NAME").as_bytes(), w.host.talk(strref as u32).as_slice());
        // The chart's rows are LB_ABILITY's items, the first row selected; its first cell highlighted (the frame pulses).
        let log = log(&mut menu);
        assert!(log.contains("abilities: the feats chart: "), "{log}");
    }

    #[test]
    fn a_powers_zone_is_the_rooms_force_rating() {
        use tsl_world::gff::{Reader, Reads};
        let Some((_w, r, _player, _menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        let id = r.server.party.creatures[0];
        let area = r.server.area.as_ref().expect("the area");
        let c = area.creature(tsl_world::ObjectId(id)).expect("the Exile");
        let room = tsl_walkmesh::room_index(&area.walkmesh, c.data.object.position(), false).unwrap_or(-1);
        let are = r.server.resman.read(&r.server.module.entry_area, tsl_formats::ResType(2012)).ok().flatten().expect("the .are");
        let f = tsl_world::gff::File::new(&are).expect("a GFF");
        let top = f.top_level().expect("the top struct");
        let first = f.list(top, b"Rooms").and_then(|l| f.list_element(&l, 0)).map_or(0, |s| f.int(s, "ForceRating", 0).1 as i32);
        assert_eq!(crate::menu_data::alignment_zone(&r, id), if room >= 0 { first } else { 0 }, "room {room}, the first rating {first}");
        // A creature not in the area: 0.
        assert_eq!(crate::menu_data::alignment_zone(&r, 0x7fff_fffe), 0);
    }

    /// The frames CSWGuiSkillFlow::Draw draws for the pane's chart (UIBIT_ABI_BACK): (x, y, size, colour, alpha).
    fn frames(w: &mut MemWorld<ResHost>, menu: &crate::gui_menu::InGameMenu) -> Vec<(i32, i32, i32, [f32; 3], f32)> {
        let m = w.manager;
        w.tcall(crate::gui::F_DETERMINE_NEED_TO_DRAW, m, &[]).expect("draw test");
        w.reset_scratch();
        menu.overlay_draws(w)
            .into_iter()
            .filter_map(|d| match d {
                tsl_gui::mem::Draw::Image { name, x, y, w, color, alpha, .. } if name == b"uibit_abi_back" => Some((x, y, w, color, alpha)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_panes_are_flow_charts() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Abilities)).expect("open");
        let text = |w: &mut MemWorld<ResHost>, menu: &crate::gui_menu::InGameMenu, tag: &str| -> String {
            let (class, c) = menu.controls().iter().find(|t| t.0 == tag).map(|t| (t.1, t.2)).unwrap_or_else(|| panic!("no {tag}"));
            crate::gui_menu::text_of(w, class, c)
        };
        // The skills pane draws no chart.
        assert!(frames(&mut w, &menu).is_empty());
        for pane in ["powers", "feats"] {
            menu.input(&mut w, &mut r, &player, 0x29).expect("pane");
            let f = frames(&mut w, &menu);
            assert!(!f.is_empty(), "the {pane} chart is drawn: {}", log(&mut menu));
            // State 6: the dark frame, the highlight colour for the highlighted cell, which pulses (the
            // frame's params' bit 0: CSWGuiImage::Draw takes the pulsing alpha). One such cell, the first (the topmost row's
            // leftmost).
            let pulse = w.rf32(tsl_gui::addr::PULSE_ALPHA).unwrap_or(1.0);
            let lit: Vec<_> = f.iter().filter(|c| c.3 == tsl_render::gui_colours::HIGHLIGHT).collect();
            assert_eq!(lit.len(), 1, "{f:?}");
            assert_eq!((lit[0].0, lit[0].1, lit[0].4), (f[0].0, f[0].1, pulse));
            assert!(f[1..].iter().all(|c| c.3 == tsl_render::gui_colours::DARK && c.4 == 1.0), "{f:?}");
            let first = text(&mut w, &menu, "LBL_NAME");
            assert!(!first.is_empty(), "the {pane} pane shows its first cell");
            // Down: the next row's first cell (or the same row when there is only one).
            menu.input(&mut w, &mut r, &player, crate::gui_menu::EV_DOWN).expect("down");
            let rows: Vec<i32> = {
                let mut ys: Vec<i32> = f.iter().map(|c| c.1).collect();
                ys.dedup();
                ys
            };
            let second = text(&mut w, &menu, "LBL_NAME");
            if rows.len() > 1 {
                assert_ne!(first, second, "the {pane} chart's second row");
            }
            // A press on the first frame: LB_ABILITY's 0x1f8 selects that cell again.
            let (x, y, size) = (f[0].0, f[0].1, f[0].2);
            let m = w.manager;
            w.tcall(crate::gui::F_MOUSE_MOVE, m, &[(x + size / 2) as u32, (y + size / 2) as u32]).expect("move");
            w.reset_scratch();
            menu.mouse_moved(&mut w, &mut r, &player).expect("moved");
            menu.click(&mut w, &mut r, &player, true).expect("down");
            menu.click(&mut w, &mut r, &player, false).expect("up");
            let l = log(&mut menu);
            assert!(l.contains("abilities: press on LB_ABILITY"), "{l}");
            assert_eq!(text(&mut w, &menu, "LBL_NAME"), first, "{l}");
        }
    }

    /// virtual method's 0x29: from the skills pane it goes to the powers pane only when
    /// says the member's last class is a Jedi class (CSWClass::IsJedi), else to the
    /// feats; the powers go on to the feats and the feats back to the skills. 301NAR-party: Meetra
    /// is a Jedi, Atton is not.
    #[test]
    fn the_powers_pane_is_a_jedis() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        // Mira out, T3-M4 in (the party screen), so that a member without a Jedi class is among them.
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Party)).expect("open");
        for tag in ["BTN_NPC7", "BTN_NPC8", "BTN_DONE"] {
            assert!(menu.click_control(&mut w, &mut r, &player, tag).expect("click"), "{tag}");
        }
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Abilities)).expect("open");
        let pane = |menu: &mut crate::gui_menu::InGameMenu| -> String {
            let l = log(menu);
            let line = l.lines().rev().find(|x| x.starts_with("abilities: ")).unwrap_or_default().to_string();
            ["Skills:", "Powers:", "Feats:"].into_iter().find(|p| line.contains(&format!(" {p}"))).unwrap_or_default().to_string()
        };
        // Every member of the party: the skills pane goes to the powers when the last class is a Jedi
        // class (classes 3-5 and 0xb-0x10), else to the feats; then the chain goes on to the skills.
        let members = crate::menu_data::party(&r);
        let mut jedi = 0;
        for (n, &id) in members.iter().enumerate() {
            let c = crate::menu_data::creature(&r, id).expect("a party member");
            let k = &c.stats.rules;
            let last = k.classes[k.class_count as usize - 1].class as i32;
            let is_jedi = matches!(last, 3..=5 | 0xb..=0x10);
            jedi += usize::from(is_jedi);
            let _ = log(&mut menu);
            menu.input(&mut w, &mut r, &player, 0x29).expect("pane");
            let first = pane(&mut menu);
            assert_eq!(first, if is_jedi { "Powers:" } else { "Feats:" }, "member {n}, last class {last}");
            if is_jedi {
                menu.input(&mut w, &mut r, &player, 0x29).expect("pane");
                assert_eq!(pane(&mut menu), "Feats:");
            }
            menu.input(&mut w, &mut r, &player, 0x29).expect("pane");
            assert_eq!(pane(&mut menu), "Skills:", "member {n}");
            menu.input(&mut w, &mut r, &player, EV_NEXT_MEMBER).expect("next member");
        }
        assert!(jedi >= 1 && jedi < members.len(), "the exile is a Jedi, the droid is not: {jedi} of {}", members.len());
        eprintln!("{} members, {jedi} with a Jedi last class", members.len());
    }
}
