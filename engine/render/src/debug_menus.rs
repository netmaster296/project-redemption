//! The developer debug menus and the main menu's developer warp
//! start, as logic over traits. The panels that draw them are gui_debug.rs's.

use tsl_formats::gff::{Gff, Value};
use tsl_world::rules_load::{self, BaseItem, Cells, Feat, Feats, Files, Skill, Source, Spell};

/// The layout and its two controls (the constructors load LB_OPTIONS first, LBL_BUILD second, both added).
pub const GUI: &str = "debug_p";
pub const LIST_TAG: &str = "LB_OPTIONS";
pub const BUILD_TAG: &str = "LBL_BUILD";
pub const BUILD_NUMBER: &str = "427";
pub const BUILD_PREFIX: &str = "Build: ";

/// The label's text: `"Build: " + `.
pub fn build_text() -> String {
    format!("{BUILD_PREFIX}{BUILD_NUMBER}")
}

pub const BACK: &str = "Back";
pub const ADD: &str = "Add ";
pub const ADD_POWER: &str = "Add Power";
pub const ADD_SKILL: &str = "Add Skill";
pub const ADD_FEAT: &str = "Add Feat";
/// The text of a base item without a name (`Format("No StrRef: %s", the Label cell)`).
pub fn no_strref(label: &str) -> String {
    format!("No StrRef: {label}")
}

/// The four panels, by the in-game GUI's field that holds each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    CreateItem = 0x58,
    CreateItemSub = 0x5c,
    LoadModule = 0x70,
    PowersFeatsSkills = 0x74,
}

/// What a menu asks of the in-game GUI, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// CSWGuiManager::PlayGuiSound(1) through the panel's manager.
    Sound(u32),
    Hide(Panel),
    Show(Panel),
    /// CSWGuiCreateItemSubMenu::LoadItems(base item).
    LoadItems(i32),
    /// CreateMainPowersFeatsSkillsMenu: the three-entry list again.
    PowersFeatsSkillsMain,
}

// --- the world the menus act on ------------------------------------------------------------------------

/// What the callbacks reach in the game: the player's creature (GetPlayerCreatureId, then
/// GetCreatureByGameObjectID) and its stats object, and the module start.
pub trait DebugWorld {
    /// The player's creature exists.
    fn player_exists(&mut self) -> bool;
    /// The stats', the number of classes.
    fn class_count(&mut self) -> u8;
    /// CSWSCreatureStats::GetLevel(0).
    fn level(&mut self) -> u8;
    /// : the spell is known and can be used.
    fn can_cast(&mut self, spell: i32) -> bool;
    /// : the spell added to that class's known spells (the game's own checks follow).
    fn add_known_spell(&mut self, class_slot: u8, spell: i32);
    /// CSWSCreatureStats::HasFeat, AddFeat.
    fn has_feat(&mut self, feat: u16) -> bool;
    fn add_feat(&mut self, feat: u16);
    fn set_skill_rank(&mut self, skill: u8, rank: u8);
    /// CClientExoApp::CreatureAcquireItem(the player's creature id, CResRef(resource name)).
    fn acquire_item(&mut self, resref: &str);
    fn warp(&mut self, module: &str);
}

// --- the rules' tables ----------------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct Rules {
    pub base_items: Vec<BaseItem>,
    /// BASEITEMS.2da's Label cells, row by row (the text of an item without a name).
    pub base_labels: Vec<String>,
    pub spells: Vec<Spell>,
    pub feats: Vec<Feat>,
    /// : the ids of the defined feats.
    pub defined_feats: Vec<u16>,
    pub skills: Vec<Skill>,
}

impl Rules {
    /// The tables the game's loaders fill from the 2DAs `read` gives (a lower-case resource name's bytes).
    pub fn load(read: impl FnMut(&str) -> Option<Vec<u8>>) -> Rules {
        let mut files = Files(read);
        let base_items = rules_load::load_base_items(&mut files).unwrap_or_default();
        let base_labels = match files.open(b"BASEITEMS") {
            Some(t) => (0..t.rows()).map(|row| String::from_utf8_lossy(&t.string(row, b"Label").0).into_owned()).collect(),
            None => Vec::new(),
        };
        let spells = rules_load::load_spells(&mut files).unwrap_or_default();
        let Feats { feats, defined, .. } = rules_load::load_feats(&mut files).unwrap_or(Feats { feats: Vec::new(), defined: Vec::new(), master: Vec::new() });
        let skills = rules_load::load_skills(&mut files).unwrap_or_default();
        Rules { base_items, base_labels, spells, feats, defined_feats: defined, skills }
    }

    /// CSWSpellArray::GetSpell: none outside the array.
    pub fn spell(&self, i: i32) -> Option<&Spell> {
        usize::try_from(i).ok().and_then(|i| self.spells.get(i))
    }

    /// CSWRules::GetFeat: none outside the array.
    pub fn feat(&self, id: u16) -> Option<&Feat> {
        self.feats.get(usize::from(id))
    }
}

// --- the up and down counters -------------------------------------------------------------------------

/// The events the menus' virtual method switches on.
pub const EV_BACK: [u32; 2] = [0x28, 0x2e];
pub const EV_UP: [u32; 2] = [0x31, 0x3d];
pub const EV_DOWN: [u32; 2] = [0x32, 0x3e];

/// The value LoadItems' clear leaves in the sub menu's counter.
pub const SUB_CLEARED: i32 = -99;

/// What the counter does on an up or down event. The four menus differ only in where the count comes from and how
/// the end is tested, and the sub menu repairs its cleared value (-99) first:
/// - `Counter::CreateItem(n)`: up: above 0 one less, at 0 `n`; down: below `n` one more, at `n` 0.
/// - `Counter::Sub(count)`: the same with `count` but up from 0 gives
/// `count - 1`, and a -99 becomes -1 first.
/// - `Counter::Other(field)`: up: above 0 one less, at 0 `field - 1`; down: below `field` one
/// more, else at `field - 1` 0. `field` is, which no constructor of these two menus writes (the heap's
/// leftover; the standalone's memory is zeroed, so 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counter {
    CreateItem(i32),
    Sub(i32),
    Other(i32),
}

impl Counter {
    pub fn up(self, nav: i32) -> i32 {
        match self {
            Counter::CreateItem(n) => {
                if nav > 0 {
                    nav - 1
                } else if nav == 0 {
                    n
                } else {
                    nav
                }
            }
            Counter::Sub(count) => {
                let nav = if nav == SUB_CLEARED { -1 } else { nav };
                if nav > 0 {
                    nav - 1
                } else if nav == 0 {
                    count.wrapping_sub(1)
                } else {
                    nav
                }
            }
            Counter::Other(field) => {
                if nav > 0 {
                    nav - 1
                } else if nav == 0 {
                    field.wrapping_sub(1)
                } else {
                    nav
                }
            }
        }
    }

    pub fn down(self, nav: i32) -> i32 {
        match self {
            Counter::CreateItem(n) => {
                if nav < n {
                    nav + 1
                } else if nav == n {
                    0
                } else {
                    nav
                }
            }
            Counter::Sub(count) => {
                let nav = if nav == SUB_CLEARED { -1 } else { nav };
                if nav < count {
                    nav + 1
                } else if nav == count {
                    0
                } else {
                    nav
                }
            }
            Counter::Other(field) => {
                if nav < field {
                    nav + 1
                } else if nav == field.wrapping_sub(1) {
                    0
                } else {
                    nav
                }
            }
        }
    }

    /// One input event (`pressed` the event's argument): Back's own effect is the caller's; up and down move the
    /// counter and click when the panel has a manager. The panel's own HandleInputEvent follows in every case.
    pub fn event(self, nav: &mut i32, event: u32, pressed: bool, has_manager: bool) -> Vec<Effect> {
        if !pressed {
            return Vec::new();
        }
        if EV_UP.contains(&event) {
            *nav = self.up(*nav);
        } else if EV_DOWN.contains(&event) {
            *nav = self.down(*nav);
        } else {
            return Vec::new();
        }
        if has_manager { vec![Effect::Sound(1)] } else { Vec::new() }
    }
}

// --- the Create Item menu -------------------------------------------------------------------------

/// CSWGuiCreateItemMenu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateItemMenu {
    /// "Back", then the base items' texts (the button at ID i is the base item i - 1).
    pub entries: Vec<String>,
    pub nav: i32,
}

impl CreateItemMenu {
    /// The constructor's list: `text(strref)` the talk table's string. A base item whose name's strref is 0 shows
    /// "No StrRef: " and its row's Label; the others the name (CSWBaseItem's first dword through CTlkTable::Fetch).
    pub fn new(rules: &Rules, text: &dyn Fn(i32) -> String) -> CreateItemMenu {
        let mut entries = vec![BACK.to_string()];
        for (i, item) in rules.base_items.iter().enumerate() {
            entries.push(if item.name != 0 { text(item.name) } else { no_strref(rules.base_labels.get(i).map(String::as_str).unwrap_or("")) });
        }
        CreateItemMenu { entries, nav: 0 }
    }

    /// `**`: the number of base items.
    pub fn count(&self) -> i32 {
        self.entries.len() as i32 - 1
    }

    /// virtual method.
    pub fn input(&mut self, event: u32, pressed: bool, has_manager: bool) -> Vec<Effect> {
        if !pressed {
            return Vec::new();
        }
        if EV_BACK.contains(&event) {
            return vec![Effect::Hide(Panel::CreateItem)];
        }
        Counter::CreateItem(self.count()).event(&mut self.nav, event, pressed, has_manager)
    }

    /// The button with ID `id` released with the press set: Back, or base item `id - 1`.
    pub fn press(&self, id: usize, pressed: bool) -> Vec<Effect> {
        if !pressed || id >= self.entries.len() {
            return Vec::new();
        }
        if id == 0 {
            return vec![Effect::Hide(Panel::CreateItem)];
        }
        vec![Effect::Hide(Panel::CreateItem), Effect::LoadItems(id as i32 - 1), Effect::Show(Panel::CreateItemSub)]
    }
}

// --- the item sub menu ----------------------------------------------------------------------------

/// What LoadItems reads of a UTI blueprint: TemplateResRef (default "BAD_BLUEPRINT"), BaseItem (None when the field is
/// missing: its success flag is 0) and LocalizedName.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Uti {
    pub template: String,
    pub base_item: Option<i32>,
    pub name: Option<tsl_formats::gff::LocString>,
}

/// CResRef::CResRef(char *)'s default for a missing TemplateResRef: "BAD_BLUEPRINT" through the lowercasing copy.
pub const BAD_BLUEPRINT: &str = "bad_blueprint";

/// A UTI's fields as LoadItems reads them (CResGFF's ReadFieldCResRef, ReadFieldINT, ReadFieldCExoLocString).
pub fn read_uti(bytes: &[u8]) -> Option<Uti> {
    let gff = Gff::parse(bytes).ok()?;
    let template = match gff.root.get("TemplateResRef") {
        Some(Value::ResRef(r)) => r.to_string(),
        _ => BAD_BLUEPRINT.to_string(),
    };
    let base_item = gff.root.get("BaseItem").and_then(Value::as_int).map(|v| v as i32);
    let name = match gff.root.get("LocalizedName") {
        Some(Value::LocString(l)) => Some(l.clone()),
        _ => None,
    };
    Some(Uti { template, base_item, name })
}

/// CExoLocString::GetString(language 0, gender 0) as LoadItems takes it: the inline string for language * 2 + gender,
/// else the talk table's text for the strref (when the table gives one that is not empty); "" when neither.
pub fn loc_text(name: &tsl_formats::gff::LocString, tlk: &dyn Fn(u32) -> Option<String>) -> String {
    if let Some((_, s)) = name.strings.iter().find(|(id, _)| *id == 0) {
        return s.clone();
    }
    match name.strref.and_then(tlk) {
        Some(s) if !s.is_empty() => s,
        _ => String::new(),
    }
}

/// The sub menu's two CExoStringLists and counter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreateItemSubMenu {
    pub texts: Vec<String>,
    pub resources: Vec<String>,
    /// : 0 from the constructor, -99 after a clear.
    pub nav: i32,
}

impl CreateItemSubMenu {
    /// LoadItems(base item): every blueprint, in the order the resource list gives, whose BaseItem field
    /// reads and equals `base_item`, as "name (template)" and the resource's name. (the game's list is
    /// `CExoResMan::GetResOfType(0x7e9, 0)`: the key tables' order; the caller's order is the standalone's.)
    pub fn load(&mut self, base_item: i32, utis: &[(String, Uti)], tlk: &dyn Fn(u32) -> Option<String>) {
        self.texts.clear();
        self.resources.clear();
        for (resource, uti) in utis {
            if uti.base_item == Some(base_item) {
                let name = uti.name.as_ref().map(|n| loc_text(n, tlk)).unwrap_or_default();
                self.texts.push(format!("{name} ({})", uti.template));
                self.resources.push(resource.clone());
            }
        }
    }

    /// The buttons: "Back", then the texts.
    pub fn entries(&self) -> Vec<String> {
        std::iter::once(BACK.to_string()).chain(self.texts.iter().cloned()).collect()
    }

    /// run when the panel is taken down: the list cleared, the lists emptied, the counter -99.
    pub fn clear(&mut self) {
        self.texts.clear();
        self.resources.clear();
        self.nav = SUB_CLEARED;
    }

    pub fn input(&mut self, event: u32, pressed: bool, has_manager: bool) -> Vec<Effect> {
        if !pressed {
            return Vec::new();
        }
        if EV_BACK.contains(&event) {
            self.clear();
            return vec![Effect::Hide(Panel::CreateItemSub)];
        }
        let count = self.entries().len() as i32;
        Counter::Sub(count).event(&mut self.nav, event, pressed, has_manager)
    }

    /// A button released with the press set: Back, or item `id - 1`
    pub fn press<W: DebugWorld + ?Sized>(&mut self, id: usize, pressed: bool, world: &mut W) -> Vec<Effect> {
        if !pressed {
            return Vec::new();
        }
        if id == 0 {
            self.clear();
            return vec![Effect::Hide(Panel::CreateItemSub), Effect::Show(Panel::CreateItem)];
        }
        if let Some(resource) = self.resources.get(id - 1).cloned() {
            world.acquire_item(&resource);
        }
        self.clear();
        vec![Effect::Hide(Panel::CreateItemSub)]
    }
}

// --- the load module menu and the module list ---------------------------------------------------

pub fn list_files(into: &mut Vec<String>, files: &[String], ext: &str) {
    for f in files {
        let lower = f.to_ascii_lowercase();
        if !lower.ends_with(ext) {
            continue;
        }
        let at = into.partition_point(|have| *have < lower);
        into.insert(at, lower);
    }
}

/// The `.mod` and `.rim` lists of the places the engine looks, in its order (`HD0:localized\<language>\modules`, any
/// extra folders, `DOCMODS:<language>` with the mods folder on, then `MODULES:` and `live1` to `live6` + ":modules"
/// when set): one `Vec` of file names per place.
pub fn module_lists(places: &[Vec<String>]) -> (Vec<String>, Vec<String>) {
    let (mut mods, mut rims) = (Vec::new(), Vec::new());
    for files in places {
        list_files(&mut mods, files, ".mod");
        list_files(&mut rims, files, ".rim");
    }
    (mods, rims)
}

/// The resource types the constructors list (GetDirectoryList's third argument): .mod and .rim.
pub const MOD_TYPE: u16 = 0x7db;
pub const RIM_TYPE: u16 = 0xbba;
/// The alias for the install's modules folder.
pub const MODULES_ALIAS: &str = "MODULES:";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
    pub language: String,
    pub extra: Vec<String>,
    pub docmods: bool,
}

impl Default for Places {
    fn default() -> Places {
        Places { language: "english".to_string(), extra: Vec::new(), docmods: false }
    }
}

impl Places {
    /// (1),... until it answers 0: the place names.
    pub fn names(&self) -> Vec<String> {
        let mut out = vec![format!("HD0:localized\\{}", self.language)];
        out.extend(self.extra.iter().cloned());
        if self.docmods {
            out.push(format!("DOCMODS:{}", self.language));
        }
        out
    }
}

/// The directories listed for modules in order: each place's `\modules`, then `MODULES:`.
/// Each is listed twice: `.mod` files first, then `.rim` files.
pub fn module_dirs(places: &[String]) -> Vec<String> {
    let mut out: Vec<String> = places.iter().map(|p| format!("{p}\\modules")).collect();
    out.push(MODULES_ALIAS.to_string());
    out
}

/// Gather `.mod` and `.rim` module listings across all search directories in priority order.
pub fn gather_module_lists(places: &[String], list: &mut dyn FnMut(&str, u16) -> Vec<String>) -> (Vec<String>, Vec<String>) {
    let (mut mods, mut rims) = (Vec::new(), Vec::new());
    for dir in module_dirs(places) {
        let files = list(&dir, MOD_TYPE);
        list_files(&mut mods, &files, ".mod");
        let files = list(&dir, RIM_TYPE);
        list_files(&mut rims, &files, ".rim");
    }
    (mods, rims)
}

/// The events a button factory registers on the button it makes, in its order: 0x27 (the release over the control) and 0x2d (the accept
/// key), each with the panel as the target and the menu's callback as the handler (AddEvent, which replaces an event's
/// handler or adds one).
pub const EVENT_CLICK: u32 = 0x27;
pub const EVENT_ACCEPT: u32 = 0x2d;

/// The three places buttons are made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Factory {
    /// : the Create Item menus' and the powers, feats and skills menu's.
    Items,
    /// : the Load Module menu's: the twin whose registrations come in the other order.
    LoadModule,
    /// own inline copy, the main menu's developer list.
    MainMenu,
}

impl Factory {
    /// The factory's address (the inline copy's is the function it is inlined in).
    pub fn address(self) -> u32 {
        match self {
            Factory::Items => 0x008b_fe30,
            Factory::LoadModule => 0x008c_17f0,
            Factory::MainMenu => 0x0088_2c00,
        }
    }

    pub fn events(self) -> [u32; 2] {
        match self {
            Factory::Items | Factory::MainMenu => [EVENT_CLICK, EVENT_ACCEPT],
            Factory::LoadModule => [EVENT_ACCEPT, EVENT_CLICK],
        }
    }
}

/// The handler (the callback address the menu's constructor or list builder passes the factory) of a row of the panel. The Back button of
/// a menu has its own handler; the powers, feats and skills menu has one handler per list (and three on its main list).
pub fn handler(panel: Panel, mode: Option<Mode>, row: usize) -> u32 {
    match panel {
        Panel::CreateItem => {
            if row == 0 {
                0x008c_2140
            } else {
                0x008c_21a0
            }
        }
        Panel::CreateItemSub => {
            if row == 0 {
                0x008b_fa40
            } else {
                0x008b_faa0
            }
        }
        Panel::LoadModule => 0x008c_1930,
        Panel::PowersFeatsSkills => match mode.unwrap_or(Mode::Main) {
            Mode::Main => [0x008b_ff80, 0x008b_ffb0, 0x008b_ffe0][row.min(2)],
            Mode::Powers => 0x008c_0880,
            Mode::Feats => 0x008c_0a00,
            Mode::Skills => 0x008c_0bd0,
        },
    }
}

/// The main menu's developer list's handler for both events.
pub const MAIN_MENU_HANDLER: u32 = 0x0088_3560;

/// "zzzzzzzz.zzz", what an exhausted list stands in with.
pub const SENTINEL: &str = "zzzzzzzz.zzz";
const SKIP: &str = "_s.rim";

/// CExoString::SubString(0, strlen - 4): the extension (any four characters) cut off.
fn strip4(text: &str) -> String {
    let n = text.len().saturating_sub(4);
    text.get(..n).unwrap_or("").to_string()
}

/// The merge of : the two sorted lists walked together, the rim's
/// name taken first when it is at or before the mod's (case folded, extensions cut), and a mod with the same name
/// passed over with it; `_s.rim` files skipped (a mod's name holding "_s.rim" skips the next **rim**: the engine
/// increments the rim index in that branch too). Returns the names, extensions cut.
pub fn merge_modules(mods: &[String], rims: &[String]) -> Vec<String> {
    merge_modules_checked(mods, rims).0
}

pub fn merge_modules_checked(mods: &[String], rims: &[String]) -> (Vec<String>, bool) {
    let (mut r, mut m) = (0usize, 0usize);
    let mut out = Vec::new();
    while r < rims.len() || m < mods.len() {
        let rim = if r < rims.len() {
            if rims[r].contains(SKIP) {
                r += 1;
                continue;
            }
            rims[r].clone()
        } else {
            SENTINEL.to_string()
        };
        let module = if m < mods.len() {
            if mods[m].contains(SKIP) {
                // the game's branch bumps the rim index and never the mod's: once the rims are used up it spins here for
                // ever (no data has a.mod holding "_s.rim"); the walk ends instead.
                if r >= rims.len() {
                    return (out, true);
                }
                r += 1;
                continue;
            }
            mods[m].clone()
        } else {
            SENTINEL.to_string()
        };
        let (rim, module) = (strip4(&rim), strip4(&module));
        // `operator<=(lower(rim), lower(module))`: strcmp <= 0.
        if rim.to_ascii_lowercase() <= module.to_ascii_lowercase() {
            r += 1;
            if rim == module {
                m += 1;
            }
            out.push(rim);
        } else {
            m += 1;
            out.push(module);
        }
    }
    (out, false)
}

/// CSWGuiLoadModuleDebugMenu: one button per merged name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadModuleMenu {
    pub entries: Vec<String>,
    pub nav: i32,
    /// never written by the constructor.
    pub field: i32,
}

impl LoadModuleMenu {
    pub fn new(places: &[Vec<String>]) -> LoadModuleMenu {
        let (mods, rims) = module_lists(places);
        LoadModuleMenu { entries: merge_modules(&mods, &rims), nav: 0, field: 0 }
    }

    pub fn input(&mut self, event: u32, pressed: bool, has_manager: bool) -> Vec<Effect> {
        if !pressed {
            return Vec::new();
        }
        if EV_BACK.contains(&event) {
            return vec![Effect::Hide(Panel::LoadModule)];
        }
        Counter::Other(self.field).event(&mut self.nav, event, pressed, has_manager)
    }

    /// A button pressed: the menu hidden, the module warped to (the button's text, and
    pub fn press<W: DebugWorld + ?Sized>(&self, id: usize, pressed: bool, world: &mut W) -> Vec<Effect> {
        if !pressed {
            return Vec::new();
        }
        let Some(name) = self.entries.get(id) else { return Vec::new() };
        world.warp(name);
        vec![Effect::Hide(Panel::LoadModule)]
    }
}

// --- the powers, feats and skills menu -----------------------------------------------------------

/// CSWGuiPowersFeatsSkillsDebugMenu's lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Main = 0,
    Powers = 1,
    Skills = 2,
    Feats = 3,
}

/// What each list's entry stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// The three of the main list.
    OpenPowers,
    OpenSkills,
    OpenFeats,
    /// A power: the spell's index.
    Power(i32),
    /// A skill: its index (the button's place in the list).
    Skill(u8),
    /// A feat: its id (`defined[place in the list]`).
    Feat(u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PowersFeatsSkillsMenu {
    pub mode: Mode,
    pub entries: Vec<(String, Entry)>,
    pub nav: i32,
    pub field: i32,
}

impl Default for PowersFeatsSkillsMenu {
    /// The constructor builds the main list (CreateMainPowersFeatsSkillsMenu).
    fn default() -> PowersFeatsSkillsMenu {
        let mut m = PowersFeatsSkillsMenu { mode: Mode::Main, entries: Vec::new(), nav: 0, field: 0 };
        m.main();
        m
    }
}

impl PowersFeatsSkillsMenu {
    /// CreateMainPowersFeatsSkillsMenu: the counter 0, three buttons, the mode 0.
    pub fn main(&mut self) {
        self.nav = 0;
        self.entries = vec![(ADD_POWER.into(), Entry::OpenPowers), (ADD_SKILL.into(), Entry::OpenSkills), (ADD_FEAT.into(), Entry::OpenFeats)];
        self.mode = Mode::Main;
    }

    /// : the usable spells (UserType 1 with a name), "Add " + the name.
    pub fn powers(&mut self, rules: &Rules, text: &dyn Fn(i32) -> String) {
        self.nav = 0;
        self.entries = rules.spells.iter().enumerate().filter(|(_, s)| s.user_type == 1 && s.name != 0).map(|(i, s)| (format!("{ADD}{}", text(s.name)), Entry::Power(i as i32))).collect();
        self.mode = Mode::Powers;
    }

    /// : every skill, "Add " + its name (CSWSkill's first dword through the talk table).
    pub fn skills(&mut self, rules: &Rules, text: &dyn Fn(i32) -> String) {
        self.nav = 0;
        self.entries = rules.skills.iter().enumerate().map(|(i, s)| (format!("{ADD}{}", text(s.name)), Entry::Skill(i as u8))).collect();
        self.mode = Mode::Skills;
    }

    /// : every defined feat, "Add " + its name (CSWFeat +8).
    pub fn feats(&mut self, rules: &Rules, text: &dyn Fn(i32) -> String) {
        self.nav = 0;
        self.entries = rules.defined_feats.iter().map(|&id| (format!("{ADD}{}", rules.feat(id).map(|f| text(f.name)).unwrap_or_default()), Entry::Feat(id))).collect();
        self.mode = Mode::Feats;
    }

    /// virtual method: Back is : the list up one level (the main list when in a sub list), or the
    /// hide from the main list.
    pub fn input(&mut self, event: u32, pressed: bool, has_manager: bool) -> Vec<Effect> {
        if !pressed {
            return Vec::new();
        }
        if EV_BACK.contains(&event) {
            if self.mode == Mode::Main {
                return vec![Effect::Hide(Panel::PowersFeatsSkills)];
            }
            self.main();
            return vec![Effect::PowersFeatsSkillsMain];
        }
        Counter::Other(self.field).event(&mut self.nav, event, pressed, has_manager)
    }

    pub fn press<W: DebugWorld + ?Sized>(&mut self, id: usize, pressed: bool, rules: &Rules, text: &dyn Fn(i32) -> String, world: &mut W) -> Vec<Effect> {
        if !pressed {
            return Vec::new();
        }
        let Some(&(_, entry)) = self.entries.get(id) else { return Vec::new() };
        match entry {
            Entry::OpenPowers => {
                self.powers(rules, text);
                Vec::new()
            }
            Entry::OpenSkills => {
                self.skills(rules, text);
                Vec::new()
            }
            Entry::OpenFeats => {
                self.feats(rules, text);
                Vec::new()
            }
            Entry::Power(spell) => {
                if rules.spell(spell).is_some() && world.player_exists() {
                    add_power(rules, spell, world);
                }
                self.finish()
            }
            Entry::Feat(feat) => {
                if rules.feat(feat).is_some() && world.player_exists() {
                    add_feat(rules, feat, world, 0);
                }
                self.finish()
            }
            Entry::Skill(skill) => {
                // : the creature only; rank = level + 3 (a byte).
                if world.player_exists() {
                    let rank = world.level().wrapping_add(3);
                    world.set_skill_rank(skill, rank);
                }
                self.finish()
            }
        }
    }

    /// : the main list again, and the menu hidden.
    fn finish(&mut self) -> Vec<Effect> {
        self.main();
        vec![Effect::PowersFeatsSkillsMain, Effect::Hide(Panel::PowersFeatsSkills)]
    }
}

/// How far a prerequisite chain is followed. the engine has no limit (the shipped data has no cycle); a cycle in a
/// modded table would end its process, and ends here instead.
pub const CHAIN_LIMIT: usize = 64;

pub fn prerequisite_run(spell: &Spell) -> Vec<i32> {
    let words = spell.prerequisite_ids.iter().chain(spell.master_spell_ids.iter()).copied().chain([spell.exclusion, spell.forbid_mask, spell.require_mask, spell.form_mask]);
    words.take_while(|&w| w != -1).collect()
}

/// (the spell, the creature): the prerequisites the creature cannot cast first (recursively), then the
/// spell itself added to the last class's known spells.
pub fn add_power<W: DebugWorld + ?Sized>(rules: &Rules, spell: i32, world: &mut W) {
    add_power_at(rules, spell, world, 0);
}

fn add_power_at<W: DebugWorld + ?Sized>(rules: &Rules, spell: i32, world: &mut W, depth: usize) {
    let slot = world.class_count().wrapping_sub(1);
    let Some(s) = rules.spell(spell) else { return };
    if depth >= CHAIN_LIMIT {
        return;
    }
    for prerequisite in prerequisite_run(s) {
        if !world.can_cast(prerequisite) {
            add_power_at(rules, prerequisite, world, depth + 1);
        }
    }
    world.add_known_spell(slot, spell);
}

/// (the feat, the creature): each of the two prerequisite feats the creature
/// lacks added first (recursively), then the feat.
pub fn add_feat<W: DebugWorld + ?Sized>(rules: &Rules, feat: u16, world: &mut W, depth: usize) {
    let Some(f) = rules.feat(feat) else { return };
    if depth >= CHAIN_LIMIT {
        return;
    }
    for prerequisite in f.prereqs {
        if prerequisite != 0xffff && !world.has_feat(prerequisite) {
            add_feat(rules, prerequisite, world, depth + 1);
        }
    }
    world.add_feat(feat);
}

// --- the main menu's developer warp start --------------------------------------------------------------------

/// What does, in the game's order (each a call the standalone has no use for beyond logging, except the
/// module start itself).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WarpStep {
    StampTime,
    NewServer,
    PauseWorldTimers,
    ReadGlobal(&'static str),
    /// : the global set (G_PC_LEVEL 12 and G_PC_Align_Val 70, only when G_PC_LEVEL read 0).
    SetGlobal(&'static str, i32),
    StartSession,
    /// CSWCMessage::SendPlayerToServerMessage(1, 0, 0, 0).
    PlayerToServer,
    /// `Format("%c%s.%s %s", 's', "Module", "Load", name)` sent to every player (0xfffffffd), then SendMessageToPlayer.
    Message(String),
    Test,
    /// CClientExoApp::SetInputClass(0, 1) and DisableInput.
    InputOff,
    /// The load screen: the module's load music, ShowLoadScreen(1, 1, 0)
    /// the next hint (GetNextLoadScreenHintSTRREF(name, 0), SetLoadScreenHint).
    LoadScreen(String),
    /// and the list cleared; the panel's flags bit 7 off and its removal state 2.
    MenuTakenDown,
    MenuGone,
    /// CGuiInGame::SetGlobalUnpauseableState(1).
    Unpauseable,
}

/// The message sends (`"%c%s.%s %s"`).
pub fn module_load_message(module: &str) -> String {
    format!("{}{}.{} {}", 's', "Module", "Load", module)
}

/// G_PC_LEVEL and G_PC_Align_Val as sets them when G_PC_LEVEL read 0.
pub const DEFAULT_PC_LEVEL: i32 = 12;
pub const DEFAULT_PC_ALIGN: i32 = 70;

/// : the steps for the
/// module the list's selected name is. `g_pc_level` is what G_PC_LEVEL reads (a byte). Without the press nothing
/// happens; the module is `names[selected]` (the engine indexes the names array unchecked: out of range is not
/// answered here).
pub fn warp_start(pressed: bool, names: &[String], selected: usize, g_pc_level: u8) -> Vec<WarpStep> {
    if !pressed {
        return Vec::new();
    }
    let Some(name) = names.get(selected) else { return Vec::new() };
    let mut steps = vec![WarpStep::StampTime, WarpStep::NewServer, WarpStep::PauseWorldTimers, WarpStep::ReadGlobal("G_PC_LEVEL")];
    if g_pc_level == 0 {
        steps.push(WarpStep::SetGlobal("G_PC_LEVEL", DEFAULT_PC_LEVEL));
        steps.push(WarpStep::SetGlobal("G_PC_Align_Val", DEFAULT_PC_ALIGN));
    }
    steps.extend([
        WarpStep::StartSession,
        WarpStep::PlayerToServer,
        WarpStep::Message(module_load_message(name)),
        WarpStep::Test,
        WarpStep::InputOff,
        WarpStep::LoadScreen(name.clone()),
        WarpStep::MenuTakenDown,
        WarpStep::MenuGone,
        WarpStep::Unpauseable,
    ]);
    steps
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallArg {
    Int(u32),
    Text(String),
}

/// A call makes out of itself: the callee's address and the arguments that do not vary from run to run (a pointer to a
/// local, the result of an earlier call: left out).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExeCall {
    pub function: u32,
    pub args: Vec<CallArg>,
}

fn call(function: u32, args: &[CallArg]) -> ExeCall {
    ExeCall { function, args: args.to_vec() }
}

/// The slot of the client app internal's dispatch table (the net layer's accessor), called twice by the function and logged under this
/// address.
pub const NET_LAYER_SLOT: u32 = 0xf000_0010;

impl WarpStep {
    pub fn expected_menu_calls(&self) -> Vec<ExeCall> {
        use CallArg::{Int, Text};
        match self {
            WarpStep::StampTime => vec![call(0x005f_f000, &[])],
            WarpStep::NewServer => vec![call(0x0040_1bc0, &[Int(0)])],
            // GetWorldTimer on the client app and PauseWorldTimer on it, then the same on the server app.
            WarpStep::PauseWorldTimers => vec![call(0x0073_f3b0, &[]), call(0x0051_b050, &[]), call(0x0051_c370, &[]), call(0x0051_b050, &[])],
            // The server's global variable table, then its reader.
            WarpStep::ReadGlobal(name) => vec![call(0x0051_c890, &[]), call(0x0065_4860, &[Text((*name).to_string())])],
            WarpStep::SetGlobal(name, value) => vec![call(0x0051_c890, &[]), call(0x0065_4cc0, &[Text((*name).to_string()), Int(*value as u32)])],
            // (the string out), the slot's call and with.
            WarpStep::StartSession => vec![call(0x0073_f310, &[]), call(NET_LAYER_SLOT, &[]), call(0x0070_45b0, &[Int(0), Int(10), Int(0x10)])],
            WarpStep::PlayerToServer => vec![call(0x0073_f810, &[]), call(0x0087_a530, &[])],
            // The slot, then SendMessageToPlayer.
            WarpStep::Message(text) => vec![call(NET_LAYER_SLOT, &[]), call(0x0070_4060, &[Int(0xffff_fffd), Text(text.clone()), Int(text.len() as u32), Int(0)])],
            WarpStep::Test => vec![call(0x0073_ffc0, &[Text("test".to_string())])],
            WarpStep::InputOff => vec![call(0x0073_fee0, &[Int(0), Int(1)]), call(0x0074_02d0, &[])],
            // The module's load music, ShowLoadScreen(1, 1, 0)
            // GetNextLoadScreenHintSTRREF(name, 0) and SetLoadScreenHint (on its answer).
            WarpStep::LoadScreen(name) => vec![
                call(0x0074_0560, &[Text(name.clone())]),
                call(0x0074_05a0, &[]),
                call(0x0074_0540, &[Text(name.clone())]),
                call(0x0073_ff20, &[Int(1), Int(1), Int(0)]),
                call(0x0074_0dc0, &[Text(name.clone()), Int(0)]),
                call(0x0074_0980, &[]),
            ],
            WarpStep::MenuTakenDown => vec![call(0x0088_3c40, &[]), call(0x0041_d290, &[])],
            WarpStep::MenuGone => vec![call(0x0074_1360, &[])],
            // GetInGameGui (no argument is popped: the pushed 1 is SetGlobalUnpauseableState's).
            WarpStep::Unpauseable => vec![call(0x0073_f750, &[]), call(0x007d_0af0, &[Int(1)])],
        }
    }
}

/// Every call makes for a press on `names[selected]`, in the game's order.
pub fn expected_warp_calls(pressed: bool, names: &[String], selected: usize, g_pc_level: u8) -> Vec<ExeCall> {
    warp_start(pressed, names, selected, g_pc_level).iter().flat_map(WarpStep::expected_menu_calls).collect()
}

#[cfg(test)]
mod tests;
