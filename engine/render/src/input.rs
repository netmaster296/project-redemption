//! The game's client input as redemption --play reproduces it:
//! the key map, the mouse's hover and clicks, the cursor, the target's default actions and the
//! messages a click sends.
//!
//! - **Keys** (CClientExoAppInternal::SetEventDescriptions, keymap.2da, swkotor2.ini
//! [Keymapping]): every row `actionNNN` of keymap.2da is input event NNN, bound to the key
//! code in its `language0` column, which `[Keymapping] ActionNNN=code` replaces (the axes'
//! rows `action280a`/`b` are the two halves of event 280). ProcessInput hands the
//! events to ([`Event`]: 0xcc SelectPrev Q, 0xcd SelectNext E, 0xce ChangeChar
//! Tab, 0xcf PartyActive V (solo mode), 0xd1..0xd8 the in-game menu's screens, 0xdf the GUI
//! key Esc, 0xe0/0xf1 Pause, 0xef DefaultAction R,...) and polls the axes (0x118 W/S, 0x119
//! Z/C, 0x11c A/D) itself.

use std::collections::HashMap;

use crate::pick::{INVALID, PickKind, PickObject};

/// The input events and ProcessInput act on (keymap.2da's row numbers).
pub mod event {
    pub const MOUSE_X: u32 = 0x41;
    pub const MOUSE_Y: u32 = 0x42;
    pub const LEFT_BUTTON: u32 = 0x43;
    pub const RIGHT_BUTTON: u32 = 0x44;
    pub const WHEEL: u32 = 0x46;
    /// keymap.2da rows 200..203: the arrows (disabled in TSL's table).
    pub const MOVE_FORWARD: u32 = 200;
    /// Q (keymap.2da's "SelectPrev"):, the passive list's entry after the
    /// target (index + 1, wrapping; the first with no target). The list runs counterclockwise
    /// from the player's facing, so Q steps to the left.
    pub const SELECT_PREV: u32 = 0xcc;
    /// E ("SelectNext"):, the entry before the target (index - 1
    /// wrapping; the last with no target): to the right.
    pub const SELECT_NEXT: u32 = 0xcd;
    /// Tab: ChangeCharacterToNextLivingPartyMember(0, 1, 1).
    pub const CHANGE_CHAR: u32 = 0xce;
    /// V:, solo mode.
    pub const PARTY_ACTIVE: u32 = 0xcf;
    pub const FREELOOK: u32 = 0xd0;
    /// U I P K L J M O: CGuiInGame::ShowSWInGameGui(event − 0xd1) (equipment, inventory,
    /// character, abilities, party selection, journal, map, options).
    pub const EQUIP: u32 = 0xd1;
    pub const OPTIONS: u32 = 0xd8;
    pub const QUICKSAVE: u32 = 0xda;
    /// Ctrl: mouse look while held.
    pub const LOOKABOUT_LEFT: u32 = 0xdb;
    pub const LOOKABOUT_RIGHT: u32 = 0xdc;
    /// Shift: the alternate actions while held.
    pub const ALTERNATE_LEFT: u32 = 0xdd;
    pub const ALTERNATE_RIGHT: u32 = 0xde;
    /// Esc: ShowSWInGameGui(7) (the options), or closes the menu.
    pub const GUI: u32 = 0xdf;
    /// Pause (the Pause key) and Space: SetPausedByCombat toggled.
    pub const PAUSE_KEY: u32 = 0xe0;
    pub const PAUSE: u32 = 0xf1;
    pub const TOOLTIPS: u32 = 0xe1;
    /// 1, 2, 3: the target menu's three actions; 4, 5, 7, 6: the personal ones (the HUD's).
    pub const TARGET_LEFT: u32 = 0xe2;
    pub const TARGET_MIDDLE: u32 = 0xe4;
    pub const TARGET_RIGHT: u32 = 0xe6;
    pub const PERSONAL_POWER: u32 = 0xe8;
    pub const PERSONAL_MEDICAL: u32 = 0xea;
    pub const PERSONAL_MINES: u32 = 0xec;
    pub const PERSONAL_OTHER: u32 = 0xee;
    /// R: the target's first default action.
    pub const DEFAULT_ACTION: u32 = 0xef;
    /// F: combat mode off and the player's actions cleared.
    pub const CANCEL_COMBAT: u32 = 0xf0;
    pub const FLOURISH: u32 = 0xf2;
    pub const CLEAR_ONE_ACTION: u32 = 0xf5;
    pub const QUICKLOAD: u32 = 0x107;
    pub const STEALTH: u32 = 0x108;
    pub const SWITCH_WEAPONS: u32 = 0x109;
    pub const WALK_MODIFY: u32 = 268;
    /// The axes ProcessInput polls (PollInput 0x118, 0x119, 0x11c): the drive's up/down and
    /// left/right, the camera's turn.
    pub const ACTION_UP_DOWN: u32 = 280;
    pub const ACTION_LEFT_RIGHT: u32 = 281;
    pub const CAMERA_ROTATE: u32 = 284;
}

/// CExoInput's key codes (keymap.2da's `language0`, swkotor2.ini's [Keymapping] values) by
/// the key names keymap.2da's `character` column gives them (the table's own pairs; the test
/// `the_install_s_keymap_agrees` checks each against the install). Codes keymap.2da doesn't
/// name are left out.
pub const KEY_NAMES: &[(u32, &str)] = &[
    (7, "Left"),
    (8, "Right"),
    (9, "Up"),
    (10, "Down"),
    (21, "Del"),
    (23, "+"),
    (24, "LeftShift"),
    (25, "RightShift"),
    (28, "LeftCTRL"),
    (29, "RightCTRL"),
    (30, "Tab"),
    (31, "Escape"),
    (39, "F1"),
    (40, "F2"),
    (41, "F3"),
    (42, "F4"),
    (43, "F5"),
    (44, "F6"),
    (51, "A"),
    (52, "B"),
    (53, "C"),
    (54, "D"),
    (55, "E"),
    (56, "F"),
    (57, "G"),
    (58, "H"),
    (59, "I"),
    (60, "J"),
    (61, "K"),
    (62, "L"),
    (63, "M"),
    (65, "O"),
    (66, "P"),
    (67, "Q"),
    (68, "R"),
    (69, "S"),
    (70, "T"),
    (71, "U"),
    (72, "V"),
    (73, "W"),
    (74, "X"),
    (75, "Y"),
    (76, "Z"),
    (77, "1"),
    (78, "2"),
    (79, "3"),
    (80, "4"),
    (81, "5"),
    (82, "6"),
    (83, "7"),
    (84, "8"),
    (85, "9"),
    (87, "Space"),
    (88, "Enter"),
    (89, "CAPTLOCK"),
    (90, "PauseKey"),
];

/// The code of a key name (as keymap.2da spells it, any case).
pub fn key_code(name: &str) -> Option<u32> {
    KEY_NAMES.iter().find(|(_, n)| n.eq_ignore_ascii_case(name)).map(|(c, _)| *c)
}

/// One binding: a keymap.2da row.
#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    /// The event (the row number: action239 is 239).
    pub event: u32,
    /// For an axis row: 'a' (the positive half) or 'b'.
    pub half: Option<char>,
    pub name: String,
    pub key: u32,
    pub disabled: bool,
    /// Active in the game's input classes: icpc (the scene), icdialog (a conversation),
    /// icpcgui (a GUI up), icminigame, icfreelook.
    pub icpc: bool,
    pub icdialog: bool,
    pub icpcgui: bool,
    pub icminigame: bool,
}

/// The key bindings: keymap.2da as SetEventDescriptions reads it, swkotor2.ini's
/// [Keymapping] over it.
#[derive(Clone, Debug, Default)]
pub struct KeyMap {
    pub bindings: Vec<Binding>,
}

impl KeyMap {
    /// keymap.2da's rows, then `ini` (swkotor2.ini's text) [Keymapping]'s `ActionNNN[a|b]=code`.
    pub fn new(keymap: &tsl_formats::twoda::TwoDA, ini: Option<&str>) -> KeyMap {
        let mut bindings = Vec::new();
        for row in 0..keymap.rows() {
            let label = keymap.row_labels[row].to_ascii_lowercase();
            let Some(rest) = label.strip_prefix("action") else { continue };
            let (digits, half) = match rest.chars().last() {
                Some(c @ ('a' | 'b')) => (&rest[..rest.len() - 1], Some(c)),
                _ => (rest, None),
            };
            let Ok(event) = digits.parse::<u32>() else { continue };
            let int = |c: &str| keymap.get(row, c).and_then(|v| v.trim().parse::<i64>().ok());
            let flag = |c: &str| int(c) == Some(1);
            let Some(key) = int("language0") else { continue };
            bindings.push(Binding {
                event,
                half,
                name: keymap.get(row, "name").unwrap_or_default().to_string(),
                key: key as u32,
                disabled: flag("disabled"),
                icpc: flag("icpc"),
                icdialog: flag("icdialog"),
                icpcgui: flag("icpcgui"),
                icminigame: flag("icminigame"),
            });
        }
        let mut map = KeyMap { bindings };
        if let Some(ini) = ini {
            map.apply_ini(ini);
        }
        map
    }

    /// swkotor2.ini's [Keymapping] lines over the table.
    pub fn apply_ini(&mut self, ini: &str) {
        let mut section = false;
        for line in ini.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                section = line.eq_ignore_ascii_case("[Keymapping]");
                continue;
            }
            let Some((k, v)) = line.split_once('=').filter(|_| section) else { continue };
            let k = k.trim().to_ascii_lowercase();
            let Some(rest) = k.strip_prefix("action") else { continue };
            let (digits, half) = match rest.chars().last() {
                Some(c @ ('a' | 'b')) => (&rest[..rest.len() - 1], Some(c)),
                _ => (rest, None),
            };
            let (Ok(event), Ok(code)) = (digits.parse::<u32>(), v.trim().parse::<u32>()) else { continue };
            for b in self.bindings.iter_mut().filter(|b| b.event == event && b.half == half) {
                b.key = code;
            }
        }
    }

    /// `ActionNNN[A|B]` lines as the Key Mapping screen keeps them (the key as spelled, its code)
    /// over the table, as the ini's [Keymapping] would be.
    pub fn apply_mapping(&mut self, mapping: &[(String, u32)]) {
        for (k, code) in mapping {
            let k = k.to_ascii_lowercase();
            let Some(rest) = k.strip_prefix("action") else { continue };
            let (digits, half) = match rest.chars().last() {
                Some(c @ ('a' | 'b')) => (&rest[..rest.len() - 1], Some(c)),
                _ => (rest, None),
            };
            let Ok(event) = digits.parse::<u32>() else { continue };
            for b in self.bindings.iter_mut().filter(|b| b.event == event && b.half == half) {
                b.key = *code;
            }
        }
    }

    /// The scene's events (icpc, not disabled) a key code fires: the event and, for an axis, its
    /// half.
    pub fn scene_events(&self, key: u32) -> Vec<(u32, Option<char>)> {
        self.bindings.iter().filter(|b| b.key == key && b.icpc && !b.disabled).map(|b| (b.event, b.half)).collect()
    }

    /// The key an event is bound to.
    pub fn key_of(&self, event: u32, half: Option<char>) -> Option<u32> {
        self.bindings.iter().find(|b| b.event == event && b.half == half).map(|b| b.key)
    }
}

/// The software cursors' names. Entry 6 is the
/// game's "gui_mp_invalid" (the texture is gui_mp_invalidd).
pub const CURSORS: [&str; 72] = [
    "",
    "gui_mp_defaultu",
    "gui_mp_defaultd",
    "gui_mp_walku",
    "gui_mp_walkd",
    "gui_mp_invalidu",
    "gui_mp_invalid",
    "gui_mp_bashu",
    "gui_mp_bashd",
    "gui_mp_bashup",
    "gui_mp_bashdp",
    "gui_mp_talku",
    "gui_mp_talkd",
    "gui_mp_notalku",
    "gui_mp_notalkd",
    "gui_mp_followu",
    "gui_mp_followd",
    "gui_mp_examineu",
    "gui_mp_examined",
    "gui_mp_noexamu",
    "gui_mp_noexamd",
    "gui_mp_transu",
    "gui_mp_transd",
    "gui_mp_dooru",
    "gui_mp_doord",
    "gui_mp_useu",
    "gui_mp_used",
    "gui_mp_useup",
    "gui_mp_usedp",
    "gui_mp_magicu",
    "gui_mp_magicd",
    "gui_mp_nomagicu",
    "gui_mp_nomagicd",
    "gui_mp_dismineu",
    "gui_mp_dismined",
    "gui_mp_dismineup",
    "gui_mp_disminedp",
    "gui_mp_recmineu",
    "gui_mp_recmined",
    "gui_mp_recmineup",
    "gui_mp_recminedp",
    "gui_mp_locku",
    "gui_mp_lockd",
    "gui_mp_doorup",
    "gui_mp_doordp",
    "gui_mp_selectu",
    "gui_mp_selectd",
    "gui_mp_createu",
    "gui_mp_created",
    "gui_mp_nocreatu",
    "gui_mp_nocreatd",
    "gui_mp_killu",
    "gui_mp_killd",
    "gui_mp_nokillu",
    "gui_mp_nokilld",
    "gui_mp_healu",
    "gui_mp_heald",
    "gui_mp_nohealu",
    "gui_mp_noheald",
    "gui_mp_pickupu",
    "gui_mp_pickupd",
    "gui_mp_arrun00",
    "gui_mp_arrun01",
    "gui_mp_arrun02",
    "gui_mp_arrun03",
    "gui_mp_arrun04",
    "gui_mp_arrun05",
    "gui_mp_arrun06",
    "gui_mp_arrun07",
    "gui_mp_arrun08",
    "gui_mp_arrun09",
    "gui_mp_arrun10",
];

pub mod cursor {
    pub const DEFAULT: u32 = 1;
    pub const INVALID: u32 = 5;
    pub const BASH: u32 = 7;
    pub const TALK: u32 = 0xb;
    pub const DOOR: u32 = 0x17;
    pub const USE: u32 = 0x19;
    pub const DISABLE_MINE: u32 = 0x21;
    pub const RECOVER_MINE: u32 = 0x25;
    pub const SELECT: u32 = 0x2d;
    pub const KILL: u32 = 0x33;
}

/// SetSoftwareMouseCursor: the image for cursor `id`, its "down" one (the odd ids'
/// next) while the button is held.
pub fn cursor_image(id: u32, pressed: bool) -> &'static str {
    let id = if pressed { id + (id & 1) } else { id };
    CURSORS.get(id as usize).copied().unwrap_or("")
}

/// The default actions' kinds.
pub mod action {
    pub const TALK: u32 = 0x3ea;
    pub const ATTACK: u32 = 0x3eb;
    pub const OPEN_DOOR: u32 = 0x3f2;
    pub const DISABLE_MINE: u32 = 0x3f4;
    pub const BASH: u32 = 0x3f5;
    pub const USE: u32 = 0x3f7;
    pub const RECOVER_MINE: u32 = 0x402;
    pub const NONE: u32 = 0x404;
}

/// : the cursor of an action kind (the low 28 bits).
pub fn action_cursor(kind: u32) -> u32 {
    match kind & 0x0fff_ffff {
        0x3e9 | 0x3f7 => cursor::USE,
        0x3ea => cursor::TALK,
        0x3eb => cursor::KILL,
        0x3f2 => cursor::DOOR,
        0x3f4 => cursor::DISABLE_MINE,
        0x3f5 => cursor::BASH,
        0x402 => cursor::RECOVER_MINE,
        _ => cursor::INVALID,
    }
}

/// One default action: its kind, the GUI string (GetGUIString's number), the icon, and the
/// client function it runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DefaultAction {
    pub kind: u32,
    pub string: u32,
    pub icon: &'static str,
    pub run: Run,
    /// The entry's flag word as GetDefaultActions leaves it: 0 for every entry of its own
    /// list except the container entries it disables for a down player (`&~1`, then
    /// `&~0x1f | 0xc`: bit 0 clear, bits 2|3 set; the HUD's icon call reads bit 0 and greys the
    /// entry). The spell builder's own codes in these bits are 2, 4 and 6 (an inactive item
    /// property, and the class and uses lists); what 0xc means to the menu text isn't known.
    pub flags: u32,
}

/// The client functions the default actions run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Run {
    /// : combat mode on, 6/2 (target, 0).
    Attack,
    Bash,
    /// : 6/8 (target).
    Talk,
    /// : 6/3 (door, 0x2725) on a closed door, (door, 0x2726) on an open one.
    OpenDoor,
    /// : 6/0xb (placeable).
    Use,
    /// : 6/7 (skill 1, 0, mine, (0, 0, 0)).
    DisableMine,
    RecoverMine,
    /// i_noaction.
    Nothing,
}

/// What GetDefaultActions reads besides the target.
#[derive(Clone, Copy, Debug, Default)]
pub struct Context {
    /// The target's area's RestrictMode: no attack or bash.
    pub restrict_mode: bool,
    /// The player can use skill 1 (Demolitions; GetCanUseSkill).
    pub demolitions: bool,
    pub player_down_aside: bool,
}

/// : 4 a hostile creature, 3 another creature or a placeable without an inventory
/// 1 a door or a container, 2 a trigger (a mine), 0 anything else (an item).
pub fn category(t: &PickObject) -> u32 {
    match &t.kind {
        PickKind::Creature { hostile, .. } => {
            if *hostile {
                4
            } else {
                3
            }
        }
        PickKind::Door { .. } => 1,
        PickKind::Placeable { has_inventory, .. } => {
            if *has_inventory {
                1
            } else {
                3
            }
        }
        PickKind::Trigger { .. } => 2,
        PickKind::Item => 0,
    }
}

/// GetDefaultActions for the target. Category 0: "no
/// action". 1 and 3: a creature that isn't confused, Talk (0x173, i_dialog); a placeable without
/// an inventory, Use (0x16e, i_useplace) when useable and not a corpse, then Bash (0x170
/// i_attack) unless plot or the area restricts it; a container, Open (0x16d, or 0xbc36 "search"
/// when placeables.2da UseSearch is set or, without that cell, it is a body bag; i_openplace)
/// when useable, then Bash when locked, not plot and not restricted; a door neither open nor
/// static, Open (0x16d, i_opendoor), then Bash when locked, not plot and not restricted. 2: with
/// Demolitions, Disable (0x172, i_disablemine) for an enemy's mine, then Recover (0x5fb
/// i_recovermine). 4: Attack (0x177, i_attack) unless the area restricts it. With
/// `Context::player_down_aside` and a container whose server is 0, the Open and Bash
/// entries carry flags 0xc: the engine marks them unusable (`&~1` then `&~0x1f | 0xc`).
pub fn default_actions(t: &PickObject, c: &Context) -> Vec<DefaultAction> {
    let a = |kind, string, icon, run| DefaultAction { kind, string, icon, run, flags: 0 };
    let mut out = Vec::new();
    match category(t) {
        0 => out.push(a(action::NONE, 0x7dec, "i_noaction", Run::Nothing)),
        1 | 3 => match &t.kind {
            PickKind::Creature { confused, .. } => {
                if !*confused {
                    out.push(a(action::TALK, 0x173, "i_dialog", Run::Talk));
                }
            }
            PickKind::Placeable { useable, has_inventory, plot, locked, corpse, body_bag, use_search, f244_zero, .. } => {
                if !*has_inventory {
                    if *useable && !*corpse {
                        out.push(a(action::USE, 0x16e, "i_useplace", Run::Use));
                    }
                    if !*plot && !c.restrict_mode {
                        out.push(a(action::BASH, 0x170, "i_attack", Run::Bash));
                    }
                } else {
                    let disable = c.player_down_aside && *f244_zero;
                    if *useable {
                        let search = use_search.unwrap_or(*body_bag);
                        let mut open = a(action::USE, if search { 0xbc36 } else { 0x16d }, "i_openplace", Run::Use);
                        if disable {
                            open.flags = 0xc;
                        }
                        out.push(open);
                    }
                    if !*plot && !c.restrict_mode && *locked {
                        let mut bash = a(action::BASH, 0x170, "i_attack", Run::Bash);
                        if disable {
                            bash.flags = 0xc;
                        }
                        out.push(bash);
                    }
                }
            }
            PickKind::Door { is_static, open, plot, locked, .. } if !*open && !*is_static => {
                out.push(a(action::OPEN_DOOR, 0x16d, "i_opendoor", Run::OpenDoor));
                if !*plot && !c.restrict_mode && *locked {
                    out.push(a(action::BASH, 0x170, "i_attack", Run::Bash));
                }
            }
            _ => {}
        },
        2 => {
            if c.demolitions {
                if let PickKind::Trigger { hostile: true, .. } = t.kind {
                    out.push(a(action::DISABLE_MINE, 0x172, "i_disablemine", Run::DisableMine));
                }
                out.push(a(action::RECOVER_MINE, 0x5fb, "i_recovermine", Run::RecoverMine));
            }
        }
        _ => {
            if let PickKind::Creature { .. } = t.kind
                && !c.restrict_mode
            {
                out.push(a(action::ATTACK, 0x177, "i_attack", Run::Attack));
            }
        }
    }
    out
}

/// HandleMouseOver: the cursor over `hovered`. `gui` is a GUI control under the
/// mouse (the manager's +8), `listed` whether `hovered` is in the passive selection's list
/// `first` the target's first default action and `pressed` the left button held. (A
/// conversation, a cutscene or the free look shows the default and is the caller's.)
pub fn hover_cursor(hovered: u32, target: u32, player: u32, gui: bool, listed: bool, first: Option<&DefaultAction>, pressed: bool) -> u32 {
    if hovered == INVALID || target == INVALID || hovered == player || gui || target != hovered {
        if hovered != INVALID && listed && !gui {
            return cursor::SELECT + u32::from(pressed);
        }
        return cursor::DEFAULT + u32::from(pressed);
    }
    let id = first.map_or(cursor::DEFAULT, |f| action_cursor(f.kind));
    if pressed { id + (id & 1) } else { id }
}

/// The client's selection state: (the object under the mouse), (the target:
/// SetLastTarget), (the target when the left button went down).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clicks {
    pub hovered: u32,
    pub target: u32,
    pub pressed: u32,
}

impl Default for Clicks {
    fn default() -> Clicks {
        Clicks { hovered: INVALID, target: INVALID, pressed: INVALID }
    }
}

/// What a left button release did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Released {
    /// The object under the mouse became the target (or nothing changed: a click on nothing).
    Selected(u32),
    /// The target's first default action runs.
    Act(u32),
    /// A conversation is up, a cutscene, or the free look: nothing.
    Ignored,
}

impl Clicks {
    /// for a single press: the target is remembered.
    pub fn down(&mut self) {
        self.pressed = self.target;
    }

    /// the release the GUI didn't take (`busy`: a conversation up, the module's
    /// the free look).
    pub fn up(&mut self, busy: bool) -> Released {
        if busy {
            return Released::Ignored;
        }
        if self.pressed == INVALID || self.target != self.hovered || self.pressed != self.target {
            self.pressed = INVALID;
            if self.hovered != INVALID {
                self.target = self.hovered;
            }
            Released::Selected(self.hovered)
        } else {
            self.pressed = INVALID;
            Released::Act(self.target)
        }
    }
}

/// The open-door message's kinds (the client door's animation decides: closed 0x2726 asks to
/// open, opened1/opened2 to close).
pub const DOOR_OPEN: u16 = tsl_net::toserver::client::DOOR_OPEN;
pub const DOOR_CLOSE: u16 = tsl_net::toserver::client::DOOR_CLOSE;

/// The message a default action sends for `target` (`door_open`: the door shows opened1 or
/// opened2), as the client function writes it; None for one that sends nothing here. The
/// writers are tsl-net's `toserver::client`.
pub fn frame(run: Run, target: u32, door_open: bool) -> Option<Vec<u8>> {
    use tsl_net::toserver::client as c;
    Some(match run {
        Run::Attack | Run::Bash => c::attack(target, 0),
        Run::Talk => c::talk(target, false)?,
        Run::OpenDoor => c::open_door(target, if door_open { DOOR_CLOSE } else { DOOR_OPEN }),
        Run::Use => c::use_object(target),
        // : skill 1, demolitions (0 = disarm, 0x66 = recover).
        Run::DisableMine => c::use_skill(1, 0, target, [0.0; 3]),
        Run::RecoverMine => c::use_skill(1, 0x66, target, [0.0; 3]),
        Run::Nothing => return None,
    })
}

/// : 6/2, the object and the feat as the WORD (a target
/// menu feat attack; the plain attack and the bashes send feat 0).
pub fn attack_frame(target: u32, feat: u16) -> Vec<u8> {
    tsl_net::toserver::client::attack(target, feat)
}

/// (through ): 6/0x12 with the
/// class slot, a zero location and no last argument; the object when the target isn't INVALID.
pub fn cast_frame(spell: u32, class_slot: u8, target: u32) -> Vec<u8> {
    tsl_net::toserver::client::cast(spell, class_slot, 0, 0, 0, [0.0; 3], target)
}

pub fn use_item_frame(item: u32, target: u32, location: [f32; 3]) -> Vec<u8> {
    tsl_net::toserver::client::use_item(item, 0, 0, target, location)
}

/// : 6/0xc, what every Security button of the target menu sends
/// (`item` OBJECT_INVALID, 0x7f000000, for the skill alone; a security item's id otherwise). The
/// server's handler queues
/// AddUnlockObjectAction(target, item, 0) on a locked door or placeable.
pub fn unlock_frame(target: u32, item: u32) -> Vec<u8> {
    tsl_net::toserver::client::unlock(target, item)
}

/// -, a container's Security: with (the placeable, OBJECT_INVALID) and
/// nothing else (no clear, no hold)
/// -, a security item's entry on either: the same clear, then with
/// no hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecurityCall {
    /// The player character's actions are cleared first (CSWCObject::ClearAllActions).
    pub clears: bool,
    /// follows the message: `AutoPaused::arm_hold`.
    pub holds: bool,
    /// The 6/0xc frame.
    pub frame: Vec<u8>,
}

impl SecurityCall {
    /// : the Security entry of a locked door's list 1.
    pub fn door(target: u32) -> SecurityCall {
        SecurityCall { clears: true, holds: true, frame: unlock_frame(target, INVALID) }
    }

    /// : the Security entry of a locked container's list 1.
    pub fn placeable(target: u32) -> SecurityCall {
        SecurityCall { clears: false, holds: false, frame: unlock_frame(target, INVALID) }
    }

    pub fn item(target: u32, entry_id: u32) -> SecurityCall {
        SecurityCall { clears: true, holds: false, frame: unlock_frame(target, entry_id & 0xbfff_ffff) }
    }
}

/// class slot for a cast: the first of the client stats' two class slots whose
/// class is a Force class (3, 4, 5, 0xb, 0xc, 0xd, 0x10, 0xe, 0xf), None when neither is (the
/// cast then goes only for a droid caster, : not modelled). Spells 0x10f-0x111
/// 0x10d and 0xc9 (Wookiee Rage, the droid feats' spells) cast as slot 0 whatever the classes.
pub fn cast_class_slot(spell: u32, classes: [Option<u8>; 2]) -> Option<u8> {
    if matches!(spell, 0x10f..=0x111 | 0x10d | 0xc9) {
        return Some(0);
    }
    (0u8..2).find(|&i| classes[i as usize].is_some_and(|c| matches!(c, 3 | 4 | 5 | 0xb | 0xc | 0xd | 0x10 | 0xe | 0xf)))
}

/// What reads of a passive list entry's object: None when the object is gone
/// (GetGameObject fails), else whether it is a creature and IsHostile
///.
pub type CycleKind<'a> = &'a dyn Fn(u32) -> Option<(bool, bool)>;

/// What a Q or E did to the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cycled {
    /// This object became the target.
    Selected(u32),
    /// Every entry was dropped: the target is INVALID.
    Cleared,
    /// The target stays (the list was empty to begin with, or nothing passed the filter).
    Unchanged,
}

/// 1. An empty list: nothing happens.
/// 2. With a filter: from the last entry back, each entry whose object is gone or out of sight
/// is dropped, until a creature that IsHostile in sight is met; none met, the filter is off.
/// 3. The start: with no target (or one not in the list), the first entry forward or the last
/// back; else the target's index + 1 (wrapping to 0) forward, - 1 (wrapping to the last)
/// back.
/// 4. Up to the list's length (as it was there) entries from the start: an object gone, or one
/// passing the filter (0 any; 1 not hostile; 2 a hostile creature) but out of sight, is
/// dropped (forward stays on the index, back steps down); the first passing and in sight is
/// the new target; one failing the filter is stepped over.
/// 5. None found and the list emptied: the target is INVALID; else it stays.
pub fn cycle(list: &mut Vec<u32>, target: u32, back: bool, filter: u8, kind: CycleKind, sight: &mut dyn FnMut(u32) -> bool) -> Cycled {
    if list.is_empty() {
        return Cycled::Unchanged;
    }
    let mut seen: HashMap<u32, bool> = HashMap::new();
    let mut in_sight = |id: u32| *seen.entry(id).or_insert_with(|| sight(id));
    let mut filter = filter;
    if filter != 0 {
        let mut met = false;
        let mut c = list.len();
        while c > 0 {
            c -= 1;
            let id = list[c];
            let mut drop = true;
            if let Some((creature, hostile)) = kind(id)
                && in_sight(id)
            {
                drop = false;
                if creature && hostile {
                    met = true;
                    break;
                }
            }
            if drop {
                list.remove(c);
            }
        }
        if !met {
            filter = 0;
        }
    }
    let n = list.len() as i64;
    let mut i: i64 = match list.iter().position(|&id| id == target) {
        Some(i) if target != INVALID => {
            let i = i as i64;
            if !back {
                if i < n - 1 { i + 1 } else { 0 }
            } else if i == 0 {
                n - 1
            } else {
                i - 1
            }
        }
        _ => {
            if back {
                n - 1
            } else {
                0
            }
        }
    };
    let mut found = None;
    let mut left = n;
    while found.is_none() && !list.is_empty() && left != 0 {
        left -= 1;
        let Some(&id) = usize::try_from(i).ok().and_then(|k| list.get(k)) else { break };
        let mut drop = false;
        match kind(id) {
            None => drop = true,
            Some((creature, hostile)) => {
                let passes = filter == 0 || (filter == 1 && !hostile) || (filter == 2 && creature && hostile);
                if passes {
                    if in_sight(id) {
                        found = Some(id);
                    } else {
                        drop = true;
                    }
                }
            }
        }
        if drop {
            list.remove(i as usize);
        } else if !back {
            i += 1;
        }
        let len = list.len() as i64;
        if !back {
            if len <= i {
                i = 0;
            }
        } else {
            i -= 1;
            if i < 0 || len <= i {
                i = len - 1;
            }
        }
    }
    match found {
        Some(id) => Cycled::Selected(id),
        None if list.is_empty() => Cycled::Cleared,
        None => Cycled::Unchanged,
    }
}

pub fn drive_drops_target(timer: &mut f32, combat_mode: bool, auto_pause: f32, target: u32, speed: f32, dt: f32) -> bool {
    if combat_mode || auto_pause > 0.0 || target == INVALID || speed < 0.25 {
        *timer = 0.0;
        return false;
    }
    *timer += dt;
    if *timer >= 0.5 {
        *timer = 0.0;
        return true;
    }
    false
}

/// What ProcessInput's drive hold did this frame (`drive_hold`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveHold {
    /// Nothing: the drive is not blocked, or the hold is over and the creature takes no commands.
    Free,
    /// The drive's input is zeroed this frame: the keys have been held less than the hold.
    Held,
    /// The hold is over with the drive pushed less than 0.25: another 0.1 s.
    Again,
    /// The hold is over: CSWCObject::ClearAllActions (0x7f24c0, the server's ClearAllActions
    /// ), AbortFireForgetAnimation, SetLockOrientationToObject(OBJECT_INVALID, 0)
    /// SetEngagedState, the combat camera cleared,.
    Clear,
}

#[allow(clippy::neg_cmp_op_on_partial_ord)] // `fcomp; test ah, 0x41`: a NaN is not above 0
pub fn drive_hold(hold: &mut f32, blocked: bool, axes: (f32, f32), dt: f32, commandable: bool, speed: f32) -> DriveHold {
    if !blocked {
        return DriveHold::Free;
    }
    if axes == (0.0, 0.0) {
        *hold = -1.0;
    } else if *hold <= 0.0 {
        *hold = f32::from_bits(0x3e99_999a);
    }
    if !(*hold > 0.0) {
        return DriveHold::Free;
    }
    *hold = (*hold as f64 - dt as f64) as f32;
    if *hold > 0.0 {
        return DriveHold::Held;
    }
    if !commandable {
        return DriveHold::Free;
    }
    if speed as f64 <= 0.25 {
        *hold = f32::from_bits(0x3dcc_cccd);
        return DriveHold::Again;
    }
    DriveHold::Clear
}

pub fn mouse_drive(forward: f32, look: bool, left_held: bool) -> f32 {
    // UpDown (−forward) at most 0: `x <= 0.0` (a NaN fails it).
    if look && left_held && -forward <= 0.0 { 1.0 } else { forward }
}

/// The log line for [`mouse_drive`] taking the drive (`on`) or giving it back.
pub fn mouse_drive_line(on: bool) -> &'static str {
    if on {
        "ui: both mouse buttons held: the controlled creature goes forward (ProcessInput: mouse look and the left button, the drive's UpDown -1)"
    } else {
        "ui: both mouse buttons no longer held: the drive is the keys' again"
    }
}

/// GetCurSpeed of the drive's velocity (the control's and : motion.rs
/// `Drive::velocity`): the larger of its parts' magnitudes.
pub fn drive_speed(velocity: [f32; 2]) -> f32 {
    let (x, y) = (velocity[0].abs(), velocity[1].abs());
    if x <= y { y } else { x }
}

/// swkotor2.ini's [Autopause Options] as CClientOptions keeps them: "End Of Combat
/// Round" bit 11, "Enemy Sighted" bit 12, "Mine Sighted" bit 13, "Action Menu" bit 15, "New
/// Target Selected" bit 16 ("Party Killed" goes elsewhere).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Autopause {
    pub end_of_round: bool,
    pub enemy_sighted: bool,
    pub mine_sighted: bool,
    pub party_killed: bool,
    pub action_menu: bool,
    pub new_target: bool,
}

impl Autopause {
    /// The [Autopause Options] section of the ini's text (each value's AsINT bit 0; a key not
    /// there leaves the bit clear, as the constructor's zero).
    pub fn from_ini(ini: &str) -> Autopause {
        let mut a = Autopause::default();
        let mut section = false;
        for line in ini.lines().map(str::trim) {
            if line.starts_with('[') {
                section = line.eq_ignore_ascii_case("[Autopause Options]");
                continue;
            }
            let Some((k, v)) = line.split_once('=').filter(|_| section) else { continue };
            let on = v.trim().parse::<i32>().is_ok_and(|v| v & 1 != 0);
            match k.trim().to_ascii_lowercase().as_str() {
                "end of combat round" => a.end_of_round = on,
                "enemy sighted" => a.enemy_sighted = on,
                "mine sighted" => a.mine_sighted = on,
                "party killed" => a.party_killed = on,
                "action menu" => a.action_menu = on,
                "new target selected" => a.new_target = on,
                _ => {}
            }
        }
        a
    }
}

/// SetAutoPaused's reasons the client's input code passes.
pub mod autopause {
    pub const ENEMY_SIGHTED: u8 = 1;
    pub const ACTION_MENU: u8 = 7;
    pub const NEW_TARGET: u8 = 8;
    pub const PARTY_KILLED: u8 = 9;
    pub const MINE_SIGHTED: u8 = 0xb;
}

/// What SetAutoPaused asked of SetPausedByCombat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseCall {
    /// SetPausedByCombat(1, reason, 0).
    Pause(u8),
    /// SetPausedByCombat(0, 0, 0).
    Unpause,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AutoPaused {
    pub on: bool,
    pub hold: f32,
    pub delay: f32,
    pub reason: u8,
    pub cooldown: f32,
}

impl Default for AutoPaused {
    fn default() -> AutoPaused {
        AutoPaused { on: false, hold: 0.0, delay: 0.0, reason: 0xff, cooldown: 0.0 }
    }
}

impl AutoPaused {
    pub fn set(&mut self, on: bool, reason: u8, by_combat: bool, module_paused: bool) -> Option<PauseCall> {
        if self.on == on {
            return None;
        }
        if !on {
            self.on = false;
            return by_combat.then_some(PauseCall::Unpause);
        }
        if by_combat {
            return None;
        }
        // fcomp 0.0 / test ah, 0x41 / jne: <= 0 pauses now (NaN too).
        if !(self.hold <= 0.0 || self.hold.is_nan()) {
            self.delay = 1.0;
            self.hold = 0.0;
            self.reason = reason;
            return None;
        }
        if module_paused {
            return None;
        }
        if reason == 9 {
            if !(self.cooldown <= 0.0 || self.cooldown.is_nan()) {
                return None;
            }
            self.cooldown = 2.0;
        }
        self.on = true;
        Some(PauseCall::Pause(reason))
    }

    pub fn tick(&mut self, dt: f32, combat_mode: bool, by_combat: bool, module_paused: bool) -> Vec<PauseCall> {
        let mut calls = Vec::new();
        if self.delay <= 0.0 {
            if 0.0 < self.hold {
                self.hold -= dt;
            }
        } else {
            self.delay -= dt;
            if self.delay <= 0.0 && !combat_mode {
                calls.extend(self.set(true, 1, by_combat, module_paused));
                let reason = self.reason;
                calls.extend(self.set(true, reason, by_combat, module_paused));
                self.reason = 0xff;
            }
        }
        if 0.0 < self.cooldown {
            self.cooldown -= dt;
        }
        calls
    }

    pub fn arm_hold(&mut self) {
        if self.delay <= 0.0 {
            self.hold = 5.0;
        }
    }

    /// DoPassiveSelection's `!= -1`: a delayed pause's reason stored.
    pub fn waiting(&self) -> bool {
        self.reason != 0xff
    }
}

/// DoPassiveSelection's members of CClientExoAppInternal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Passive {
    /// : a dead (or downed party member) target kept 1.5 s in combat mode.
    pub dead_keep: f32,
    /// and : an enemy seen, held 10 s after the last sighting (UpdateCombatMode sets
    /// the timer to -1 when combat mode ends).
    pub enemy_seen: bool,
    pub enemy_timer: f32,
    pub mine_seen: bool,
    pub mine_timer: f32,
    /// : the time the target has been out of sight (dropped at 1 s).
    pub unseen: f32,
    /// bit 0: SetLastTarget's flag (a new target with flag 1: the server's
    /// CreateNewAttackActions), LookAt for the kept target; cleared each call.
    pub keep_flag: bool,
}

impl Passive {
    pub fn set_last_target(&mut self, target: &mut u32, id: u32, flag: u32) {
        self.keep_flag = *target != id && flag & 1 != 0;
        *target = id;
    }
}

impl Default for Passive {
    fn default() -> Passive {
        Passive { dead_keep: 0.0, enemy_seen: false, enemy_timer: 0.0, mine_seen: false, mine_timer: 0.0, unseen: 0.0, keep_flag: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassiveEntry {
    pub id: u32,
    pub creature: bool,
    pub hostile: bool,
    pub trigger: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Indicate {
    pub object: u32,
    pub look: bool,
    pub sighted: bool,
}

/// What DoPassiveSelection did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Passed {
    /// The target after it: INVALID for none.
    pub target: u32,
    pub indicate: Option<Indicate>,
    /// The target was chosen from the sightings (an enemy or a mine seen first): local_54.
    pub sighted: bool,
    /// SetAutoPaused(1, reason) asked.
    pub autopause: Option<u8>,
    /// : the "enemy sighted" tutorial pop-up asked (not shown here).
    pub tutorial: bool,
}

/// What DoPassiveSelection asks the world.
pub struct PassiveWorld<'a> {
    /// GetGameObject: the object exists.
    pub exists: &'a dyn Fn(u32) -> bool,
    /// The object's IsHostile.
    pub hostile: &'a dyn Fn(u32) -> bool,
    /// The server creature of the target: None when it isn't one; Some(dead, or a party member
    /// at 0 hit points or fewer).
    pub down: &'a dyn Fn(u32) -> Option<bool>,
    /// : the line of sight from the player character (cached per list entry for the
    /// call).
    pub sight: &'a mut dyn FnMut(u32) -> bool,
}

#[allow(clippy::too_many_arguments)]
pub fn passive_selection(st: &mut Passive, list: &[PassiveEntry], cone: &[u32], target: u32, combat: bool, paused: bool, pending: bool, options: &Autopause, dt: f32, w: &mut PassiveWorld) -> Passed {
    if list.is_empty() {
        // Exe (`if (local_3c!= 0)`): skips steps 1..6, drops target to INVALID
        // calls, leaves timers untouched, clears bit 0.
        st.keep_flag = false;
        return Passed { target: crate::pick::INVALID, indicate: None, sighted: false, autopause: None, tutorial: false };
    }
    let mut out = Passed { target, indicate: None, sighted: false, autopause: None, tutorial: false };
    let mut cache: HashMap<u32, bool> = HashMap::new();
    let mut seen = |w: &mut PassiveWorld, id: u32| *cache.entry(id).or_insert_with(|| (w.sight)(id));
    let mut hostile_creature = false; // local_48
    let mut no_enemy = true; // local_58
    let mut no_mine = true; // local_4c
    let mut keep = false; // local_50
    let mut sighted = false; // local_54
    for e in list {
        if !hostile_creature && (w.exists)(e.id) {
            if e.creature && e.hostile {
                no_enemy = false;
                hostile_creature = true;
            } else if e.trigger.is_some() && e.hostile {
                no_mine = false;
            }
        }
        if e.id == out.target {
            keep = true;
        }
    }
    // 2..
    if !hostile_creature || !combat || keep {
        st.dead_keep = 0.0;
    } else if st.dead_keep > 0.0 {
        st.dead_keep -= dt;
        if st.dead_keep > 0.0 {
            match (w.down)(out.target) {
                Some(true) => keep = true,
                _ => st.dead_keep = 0.0,
            }
        }
    } else if (w.down)(out.target) == Some(true) {
        st.dead_keep = 1.5;
        keep = true;
    }
    // 3. The sightings.
    let (mut enemy, mut mine) = (false, false);
    if !no_enemy || !no_mine {
        for e in list {
            if !(w.exists)(e.id) || !e.hostile || !seen(w, e.id) {
                continue;
            }
            let shows_mine = e.trigger == Some(true);
            if shows_mine {
                mine = true;
            } else {
                enemy = true;
            }
            if !paused && !pending {
                let mut chosen = None;
                if shows_mine {
                    no_mine = true;
                    if !st.mine_seen {
                        if options.mine_sighted && !combat {
                            out.autopause = Some(autopause::MINE_SIGHTED);
                        }
                        chosen = Some(e.id);
                    }
                } else {
                    no_enemy = true;
                    if !st.enemy_seen {
                        out.tutorial = true;
                        if options.enemy_sighted && !combat {
                            out.autopause = Some(autopause::ENEMY_SIGHTED);
                        }
                        chosen = Some(e.id);
                    }
                }
                if let Some(id) = chosen {
                    out.target = id;
                    keep = true;
                    sighted = true;
                    break;
                }
            }
            if no_enemy && no_mine {
                break;
            }
        }
    }
    // 4. The memories.
    if !st.enemy_seen || enemy {
        st.enemy_seen = enemy;
        st.enemy_timer = 10.0;
    } else if st.enemy_timer >= 0.0 {
        st.enemy_timer -= dt;
    } else {
        st.enemy_seen = false;
    }
    if !st.mine_seen || mine {
        st.mine_seen = mine;
        st.mine_timer = 10.0;
    } else if st.mine_timer >= 0.0 {
        st.mine_timer -= dt;
    } else {
        st.mine_seen = false;
    }
    // 5. The kept target.
    let mut done = false;
    if keep && (w.exists)(out.target) {
        // A listed entry's cached sight, else itself.
        let in_sight = seen(w, out.target);
        if !in_sight {
            st.unseen += dt;
            if st.unseen >= 1.0 {
                st.unseen = 0.0;
            } else {
                out.indicate = Some(Indicate { object: out.target, look: false, sighted: false });
                done = true;
            }
        } else {
            st.unseen = 0.0;
            out.indicate = Some(Indicate { object: out.target, look: sighted || st.keep_flag, sighted });
            done = true;
        }
    }
    // 6. A new one.
    if !done {
        if !combat || !hostile_creature {
            for &id in cone {
                if (w.exists)(id) && seen(w, id) {
                    out.target = id;
                    done = true;
                    break;
                }
            }
        } else {
            let mut friendly = None;
            for &id in cone {
                if !(w.exists)(id) {
                    continue;
                }
                if !(w.hostile)(id) {
                    friendly.get_or_insert(id);
                } else if seen(w, id) {
                    out.target = id;
                    done = true;
                    break;
                }
            }
            if !done {
                for e in list {
                    if (w.exists)(e.id) && (w.hostile)(e.id) && seen(w, e.id) {
                        out.target = e.id;
                        done = true;
                        break;
                    }
                }
            }
            if !done && let Some(id) = friendly {
                out.target = id;
                done = true;
            }
        }
    }
    if !done {
        out.target = crate::pick::INVALID;
    } else if out.indicate.is_none() {
        // Step 6's choice:.
        out.indicate = Some(Indicate { object: out.target, look: true, sighted: false });
    }
    out.sighted = sighted;
    st.keep_flag = false;
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemberCombat {
    pub id: u32,
    pub combat_mode: bool,
    pub last_attack_target: u32,
    pub second_target: u32,
    pub attacker_when_down: u32,
    pub target: u32,
}

/// What UpdateCombatMode asks the world.
pub struct CombatWorld<'a> {
    pub dead: &'a dyn Fn(u32) -> Option<bool>,
    /// The target's client creature's IsHostile: None when it isn't a creature.
    pub hostile_creature: &'a dyn Fn(u32) -> Option<bool>,
    /// The target is a door or a placeable whose server object is Locked.
    pub locked: &'a dyn Fn(u32) -> bool,
}

pub fn update_combat_mode(members: &[MemberCombat], dead_keep: f32, w: &CombatWorld) -> (Vec<bool>, bool) {
    let alive = |id: u32| id != crate::pick::INVALID && (w.dead)(id) == Some(false);
    let mut out = Vec::with_capacity(members.len());
    let mut reset = false;
    for (i, m) in members.iter().enumerate() {
        let (l, s, d) = (m.last_attack_target, m.second_target, m.attacker_when_down);
        if !m.combat_mode {
            let on = alive(l) || (s != m.id && s != l && alive(s));
            out.push(on);
            continue;
        }
        let gate = (i != 0 || dead_keep <= 0.0) && (w.hostile_creature)(m.target) != Some(true);
        let stays = !gate
            || (w.locked)(m.target)
            || alive(l)
            || (s != l && alive(s))
            || (d != l && d != s && alive(d) && (w.hostile_creature)(d) != Some(false));
        if !stays {
            reset = true;
        }
        out.push(stays);
    }
    (out, reset)
}

/// The names of the scene events for log lines.
pub fn event_name(map: &KeyMap, event: u32) -> String {
    map.bindings.iter().find(|b| b.event == event).map_or_else(|| format!("{event:#x}"), |b| b.name.clone())
}

/// A map from winit's key codes to CExoInput's, through the key's name.
pub fn winit_code(key: winit::keyboard::KeyCode) -> Option<u32> {
    use winit::keyboard::KeyCode as K;
    let name = match key {
        K::ArrowLeft => "Left",
        K::ArrowRight => "Right",
        K::ArrowUp => "Up",
        K::ArrowDown => "Down",
        K::Delete => "Del",
        K::NumpadAdd => "+",
        K::ShiftLeft => "LeftShift",
        K::ShiftRight => "RightShift",
        K::ControlLeft => "LeftCTRL",
        K::ControlRight => "RightCTRL",
        K::Tab => "Tab",
        K::Escape => "Escape",
        K::F1 => "F1",
        K::F2 => "F2",
        K::F3 => "F3",
        K::F4 => "F4",
        K::F5 => "F5",
        K::F6 => "F6",
        K::Space => "Space",
        K::Enter => "Enter",
        K::CapsLock => "CAPTLOCK",
        K::Pause => "PauseKey",
        K::Digit1 => "1",
        K::Digit2 => "2",
        K::Digit3 => "3",
        K::Digit4 => "4",
        K::Digit5 => "5",
        K::Digit6 => "6",
        K::Digit7 => "7",
        K::Digit8 => "8",
        K::Digit9 => "9",
        other => {
            let s = format!("{other:?}");
            return s.strip_prefix("Key").filter(|l| l.len() == 1).and_then(key_code);
        }
    };
    key_code(name)
}

/// keymap.2da and swkotor2.ini from the install (`game`), resolved through `read` (the
/// resource manager's 2DA lookup): the events as SetEventDescriptions describes them
/// (event_table.rs, the game's own order and rules; the ini's keys it would write back are kept in
/// memory, the player's swkotor2.ini is never written), named from keymap.2da's rows.
pub fn load_keymap(game: &std::path::Path, keymap: Option<Vec<u8>>) -> KeyMap {
    let ini = std::fs::read_to_string(game.join("swkotor2.ini")).ok();
    let Some(bytes) = keymap else { return KeyMap::default() };
    let Ok(names) = tsl_formats::twoda::TwoDA::parse(&bytes) else { return KeyMap::default() };
    match tsl_world::c2da::C2da::load(&bytes) {
        Ok(c2da) => {
            let mut table = crate::event_table::Table::default();
            let mut text = crate::event_table::IniText::new(ini.as_deref().unwrap_or(""));
            crate::event_table::set_event_descriptions(&mut table, &crate::event_table::C2daKeymap(&c2da), &mut text, 0);
            KeyMap::from_table(&table, &names)
        }
        Err(_) => KeyMap::new(&names, ini.as_deref()),
    }
}

impl KeyMap {
    /// The keyboard's events of SetEventDescriptions' table (device 0; a two-key axis as its 'a'
    /// and 'b' halves), their input classes as the bindings' flags (0 the scene, 1 a minigame, 2 a
    /// GUI, 3 a conversation), the names from keymap.2da's `name` column.
    pub fn from_table(table: &crate::event_table::Table, names: &tsl_formats::twoda::TwoDA) -> KeyMap {
        let name_of = |label: &str| {
            (0..names.rows()).find(|&r| names.row_labels[r].eq_ignore_ascii_case(label)).and_then(|r| names.get(r, "name")).unwrap_or_default().to_string()
        };
        let mut bindings = Vec::new();
        for (event, e) in &table.events {
            if e.device != 0 || *event < 200 {
                continue;
            }
            let flags = |c: u32| e.classes.contains(&c);
            let halves: Vec<(Option<char>, u32)> = if e.kind == 4 { vec![(Some('a'), e.code2), (Some('b'), e.code)] } else { vec![(None, e.code)] };
            for (half, key) in halves {
                let label = format!("action{event}{}", half.map_or(String::new(), |h| h.to_string()));
                bindings.push(Binding { event: *event, half, name: name_of(&label), key, disabled: false, icpc: flags(0), icdialog: flags(3), icpcgui: flags(2), icminigame: flags(1) });
            }
        }
        KeyMap { bindings }
    }
}

/// The scene's events by key, for printing the bindings (`ui: keys ...`).
pub fn describe(map: &KeyMap) -> HashMap<u32, Vec<String>> {
    let mut out: HashMap<u32, Vec<String>> = HashMap::new();
    for b in map.bindings.iter().filter(|b| b.icpc && !b.disabled) {
        let key = KEY_NAMES.iter().find(|(c, _)| *c == b.key).map_or_else(|| b.key.to_string(), |(_, n)| n.to_string());
        out.entry(b.event).or_default().push(key);
    }
    out
}

#[cfg(test)]
mod tests {
    /// ProcessInput's drive hold: a tap shorter than 0.3 s while actions are pending
    /// zeroes the drive and clears nothing; held past 0.3 s the actions are cleared; a creature
    /// that takes no commands is never cleared; a light push (0.25 or less) waits 0.1 s more
    /// nothing changes while the drive is not blocked.
    #[test]
    fn the_drive_keys_clear_the_actions_only_after_a_hold() {
        let dt = 1.0 / 30.0;
        let mut hold = -1.0;
        assert_eq!(drive_hold(&mut hold, false, (0.0, 1.0), dt, true, 1.0), DriveHold::Free);
        assert_eq!(hold, -1.0, "not blocked: the hold untouched");
        // A tap of five frames, then the keys let go.
        for _ in 0..5 {
            assert_eq!(drive_hold(&mut hold, true, (0.0, 1.0), dt, true, 1.0), DriveHold::Held);
        }
        assert_eq!(drive_hold(&mut hold, true, (0.0, 0.0), dt, true, 1.0), DriveHold::Free);
        assert_eq!(hold, -1.0);
        // Held: nine frames are held (0.3 s less 9/30 is still above 0 in floats), the tenth clears.
        let mut frames = 0;
        let outcome = loop {
            frames += 1;
            match drive_hold(&mut hold, true, (0.0, 1.0), dt, true, 1.0) {
                DriveHold::Held => continue,
                other => break other,
            }
        };
        assert_eq!(outcome, DriveHold::Clear);
        assert!((9..=10).contains(&frames), "{frames} frames");
        // A creature that takes no commands.
        let mut hold = -1.0;
        let mut last = DriveHold::Held;
        for _ in 0..20 {
            last = drive_hold(&mut hold, true, (1.0, 0.0), dt, false, 1.0);
        }
        assert_eq!(last, DriveHold::Free);
        // A light push waits 0.1 s at a time.
        let mut hold = 0.01;
        assert_eq!(drive_hold(&mut hold, true, (0.2, 0.0), dt, true, 0.2), DriveHold::Again);
        assert_eq!(hold.to_bits(), 0x3dcc_cccd);
    }

    use super::*;
    use glam::Vec3;

    fn obj(kind: PickKind) -> PickObject {
        PickObject { id: 0x20, kind, position: Vec3::ZERO }
    }

    /// ProcessInput: mouse look and the left button held push the drive fully forward, unless the keys
    /// push backward; either button alone does nothing to the drive. The rule is the same as process_input.rs's
    /// standalone `drive` (UpDown −1 there is the viewer's forward +1).
    #[test]
    fn both_mouse_buttons_walk_forward() {
        assert_eq!(mouse_drive(0.0, true, true), 1.0);
        assert_eq!(mouse_drive(1.0, true, true), 1.0, "W held too: forward");
        assert_eq!(mouse_drive(0.4, true, true), 1.0, "a part push forward becomes a full one");
        assert_eq!(mouse_drive(-1.0, true, true), -1.0, "S held: backward wins");
        assert_eq!(mouse_drive(0.0, true, false), 0.0, "mouse look alone");
        assert_eq!(mouse_drive(0.0, false, true), 0.0, "the left button alone");
        assert!(mouse_drive(f32::NAN, true, true).is_nan(), "x <= 0.0 fails for a NaN");
    }

    #[test]
    fn the_cursor_of_each_action_kind() {
        // table.
        assert_eq!(action_cursor(0x3ea), 0xb);
        assert_eq!(action_cursor(0x3f2), 0x17);
        assert_eq!(action_cursor(0x3e9), 0x19);
        assert_eq!(action_cursor(0x3f7), 0x19);
        assert_eq!(action_cursor(0x3eb), 0x33);
        assert_eq!(action_cursor(0x3f4), 0x21);
        assert_eq!(action_cursor(0x3f5), 7);
        assert_eq!(action_cursor(0x402), 0x25);
        assert_eq!(action_cursor(0x404), 5);
        assert_eq!(action_cursor(0xffff_ffff), 5);
        assert_eq!(action_cursor(0x1000_03ea), 0xb);
        assert_eq!(cursor_image(cursor::TALK, false), "gui_mp_talku");
        assert_eq!(cursor_image(cursor::TALK, true), "gui_mp_talkd");
        assert_eq!(cursor_image(cursor::KILL, false), "gui_mp_killu");
        assert_eq!(cursor_image(cursor::SELECT, true), "gui_mp_selectd");
        assert_eq!(cursor_image(cursor::DEFAULT, false), "gui_mp_defaultu");
    }

    #[test]
    fn a_first_click_selects_a_second_acts() {
        let mut c = Clicks::default();
        c.hovered = 5;
        c.down();
        assert_eq!(c.up(false), Released::Selected(5));
        assert_eq!(c.target, 5);
        c.down();
        assert_eq!(c.up(false), Released::Act(5));
        // A click on nothing keeps the target.
        c.hovered = INVALID;
        c.down();
        assert_eq!(c.up(false), Released::Selected(INVALID));
        assert_eq!(c.target, 5);
        // is the target when the button went down, wherever the mouse was: pressed over
        // another object and released over the target, the target's action runs.
        c.hovered = 6;
        c.down();
        c.hovered = 5;
        assert_eq!(c.up(false), Released::Act(5));
        // Pressed over the target and released over another: that one is selected.
        c.down();
        c.hovered = 6;
        assert_eq!(c.up(false), Released::Selected(6));
        assert_eq!(c.target, 6);
        assert_eq!(c.up(true), Released::Ignored);
    }

    #[test]
    fn the_default_actions() {
        let ctx = Context::default();
        let hostile = obj(PickKind::Creature { dead: false, corpse: false, hostile: true, confused: false, seen: true });
        let first = |o: &PickObject, c: &Context| default_actions(o, c).first().map(|a| a.run);
        assert_eq!(first(&hostile, &ctx), Some(Run::Attack));
        assert_eq!(first(&hostile, &Context { restrict_mode: true, ..ctx }), None);
        let friend = obj(PickKind::Creature { dead: false, corpse: false, hostile: false, confused: false, seen: true });
        assert_eq!(first(&friend, &ctx), Some(Run::Talk));
        let door = |open, locked, plot| obj(PickKind::Door { is_static: false, open, plot, locked, trap_shown: false, trap_hostile: false });
        assert_eq!(default_actions(&door(false, true, false), &ctx).iter().map(|a| a.run).collect::<Vec<_>>(), vec![Run::OpenDoor, Run::Bash]);
        assert_eq!(default_actions(&door(false, true, true), &ctx).len(), 1);
        assert!(default_actions(&door(true, false, false), &ctx).is_empty());
        let placeable = |has_inventory, locked| obj(PickKind::Placeable { useable: true, is_static: false, see_through: false, has_inventory, plot: false, locked, corpse: false, body_bag: false, use_search: None, f244_zero: true, hostile: false, disliked: false, trap_shown: false, trap_hostile: false });
        // A placeable without an inventory: Use, and Bash whether or not it is locked.
        assert_eq!(default_actions(&placeable(false, false), &ctx).iter().map(|a| a.kind).collect::<Vec<_>>(), vec![action::USE, action::BASH]);
        // A container: Open, Bash only when locked.
        assert_eq!(default_actions(&placeable(true, false), &ctx).iter().map(|a| (a.kind, a.string)).collect::<Vec<_>>(), vec![(action::USE, 0x16d)]);
        assert_eq!(default_actions(&placeable(true, true), &ctx).len(), 2);
        assert_eq!(first(&obj(PickKind::Item), &ctx), Some(Run::Nothing));
        let mine = obj(PickKind::Trigger { trap: true, hostile: true });
        assert!(default_actions(&mine, &ctx).is_empty());
        assert_eq!(first(&mine, &Context { demolitions: true, ..ctx }), Some(Run::DisableMine));
    }

    #[test]
    fn hovering() {
        let talk = DefaultAction { kind: action::TALK, string: 0x173, icon: "i_dialog", run: Run::Talk, flags: 0 };
        // Nothing under the mouse: the default (pressed: its "down" image).
        assert_eq!(hover_cursor(INVALID, 5, 1, false, false, None, false), cursor::DEFAULT);
        assert_eq!(hover_cursor(INVALID, 5, 1, false, false, None, true), 2);
        // Another object in the passive list: select.
        assert_eq!(hover_cursor(6, 5, 1, false, true, None, false), cursor::SELECT);
        // The target: its first action's.
        assert_eq!(hover_cursor(5, 5, 1, false, true, Some(&talk), false), cursor::TALK);
        assert_eq!(hover_cursor(5, 5, 1, false, true, Some(&talk), true), cursor::TALK + 1);
        // A GUI control under the mouse.
        assert_eq!(hover_cursor(5, 5, 1, true, true, Some(&talk), false), cursor::DEFAULT);
    }

    /// The frames as the client functions write them, against the recorded ones (tsl-net's
    /// c2s_frames.tsv has "7006030a0000802527": door 0x8000000a opened).
    #[test]
    fn the_frames() {
        assert_eq!(frame(Run::OpenDoor, 0x8000_000a, false).unwrap(), [0x70, 6, 3, 0x0a, 0, 0, 0x80, 0x25, 0x27]);
        assert_eq!(frame(Run::OpenDoor, 0xa, true).unwrap(), [0x70, 6, 3, 0x0a, 0, 0, 0, 0x26, 0x27]);
        assert_eq!(frame(Run::Attack, 6, false).unwrap(), [0x70, 6, 2, 6, 0, 0, 0, 0, 0]);
        assert_eq!(frame(Run::Talk, 6, false).unwrap(), [0x70, 6, 8, 6, 0, 0, 0]);
        assert_eq!(frame(Run::Use, 6, false).unwrap(), [0x70, 6, 0xb, 6, 0, 0, 0]);
        assert_eq!(frame(Run::DisableMine, 6, false).unwrap().len(), 3 + 2 + 4 + 12);
        assert_eq!(frame(Run::RecoverMine, 6, false).unwrap().len(), 3 + 2 + 4 + 12);
    }

    #[test]
    fn cycling() {
        let any = |_: u32| Some((true, false));
        let q = |list: &[u32], target| cycle(&mut list.to_vec(), target, false, 0, &any, &mut |_| true);
        let e = |list: &[u32], target| cycle(&mut list.to_vec(), target, true, 0, &any, &mut |_| true);
        // Q: forward, wrapping; with no target (or one not listed), the first.
        assert_eq!(q(&[3, 4, 5], 4), Cycled::Selected(5));
        assert_eq!(q(&[3, 4, 5], 5), Cycled::Selected(3));
        assert_eq!(q(&[3, 4, 5], INVALID), Cycled::Selected(3));
        assert_eq!(q(&[3, 4, 5], 9), Cycled::Selected(3));
        // E: back, wrapping; with no target, the last.
        assert_eq!(e(&[3, 4, 5], 4), Cycled::Selected(3));
        assert_eq!(e(&[3, 4, 5], 3), Cycled::Selected(5));
        assert_eq!(e(&[3, 4, 5], INVALID), Cycled::Selected(5));
        // An empty list leaves the target alone.
        assert_eq!(cycle(&mut Vec::new(), 9, false, 0, &any, &mut |_| true), Cycled::Unchanged);
    }

    /// The entries out of sight are dropped and stepped past; a list emptied clears the target.
    #[test]
    fn cycling_skips_what_the_player_cannot_see() {
        let any = |_: u32| Some((true, false));
        // Q from 3: 4 is out of sight (dropped, the index stays), 5 is the target.
        let mut list = vec![3, 4, 5, 6];
        assert_eq!(cycle(&mut list, 3, false, 0, &any, &mut |id| id != 4), Cycled::Selected(5));
        assert_eq!(list, vec![3, 5, 6]);
        // E from 6: 5 out of sight is dropped and the step goes on down to 4.
        let mut list = vec![3, 4, 5, 6];
        assert_eq!(cycle(&mut list, 6, true, 0, &any, &mut |id| id != 5), Cycled::Selected(4));
        assert_eq!(list, vec![3, 4, 6]);
        // Nothing in sight: every entry dropped, the target INVALID.
        let mut list = vec![3, 4];
        assert_eq!(cycle(&mut list, 3, false, 0, &any, &mut |_| false), Cycled::Cleared);
        assert!(list.is_empty());
        // An object gone is dropped too.
        let gone = |id: u32| (id != 4).then_some((true, false));
        let mut list = vec![3, 4, 5];
        assert_eq!(cycle(&mut list, 3, false, 0, &gone, &mut |_| true), Cycled::Selected(5));
        assert_eq!(list, vec![3, 5]);
    }

    /// In combat mode (filter 2) only hostile creatures in sight are cycled; without one in
    /// sight the filter is off.
    #[test]
    fn cycling_in_combat_mode() {
        // 3 and 5 friendly creatures, 4 a hostile creature, 6 a hostile placeable.
        let kind = |id: u32| {
            Some(match id {
                4 => (true, true),
                6 => (false, true),
                _ => (true, false),
            })
        };
        let mut list = vec![3, 4, 5, 6];
        assert_eq!(cycle(&mut list, INVALID, false, 2, &kind, &mut |_| true), Cycled::Selected(4));
        let mut list = vec![3, 4, 5, 6];
        assert_eq!(cycle(&mut list, 4, false, 2, &kind, &mut |_| true), Cycled::Selected(4));
        // The hostile creature out of sight: the first pass drops it and the filter goes off.
        let mut list = vec![3, 4, 5];
        assert_eq!(cycle(&mut list, 3, false, 2, &kind, &mut |id| id != 4), Cycled::Selected(5));
        assert_eq!(list, vec![3, 5]);
        // Filter 1 (no caller of the keys passes it): only non-hostile objects; none after 5
        // but 3 (wrapping), so 3.
        let mut list = vec![3, 4, 5, 6];
        assert_eq!(cycle(&mut list, 5, false, 1, &kind, &mut |_| true), Cycled::Selected(3));
    }

    /// The target drops after 0.5 s of driving at 0.25 or more (the frame times summed as
    /// floats), out of combat mode with no auto-pause pending and a target.
    #[test]
    fn driving_drops_the_target() {
        let mut t = 0.0f32;
        assert!(!drive_drops_target(&mut t, false, 0.0, 7, 0.25, 0.25));
        assert!(drive_drops_target(&mut t, false, 0.0, 7, 0.25, 0.25));
        assert_eq!(t, 0.0);
        // Too slow, in combat mode, a pause pending or no target: the timer resets.
        for (combat, pause, target, speed) in [(false, 0.0, 7, 0.2499), (true, 0.0, 7, 1.0), (false, 0.1, 7, 1.0), (false, 0.0, INVALID, 1.0)] {
            let mut t = 0.4f32;
            assert!(!drive_drops_target(&mut t, combat, pause, target, speed, 0.2));
            assert_eq!(t, 0.0);
        }
        // A pending pause of exactly 0 doesn't hold it.
        let mut t = 0.4f32;
        assert!(drive_drops_target(&mut t, false, 0.0, 7, 1.0, 0.1));
        assert_eq!(drive_speed([-0.3, 0.1]), 0.3);
        assert_eq!(drive_speed([0.1, -0.2]), 0.2);
    }

    #[test]
    fn the_ini_rebinds() {
        let mut map = KeyMap { bindings: vec![Binding { event: 239, half: None, name: "DefaultAction".into(), key: 68, disabled: false, icpc: true, icdialog: false, icpcgui: false, icminigame: false }] };
        map.apply_ini("[Game Options]\nAction239=1\n[Keymapping]\nAction239=56\n");
        assert_eq!(map.key_of(239, None), Some(56));
        assert_eq!(map.scene_events(56), vec![(239, None)]);
        assert!(map.scene_events(68).is_empty());
    }

    /// The Key Mapping screen's lines (Accept) over the table: the key as spelled, either half.
    #[test]
    fn the_key_mapping_screens_lines_rebind() {
        let b = |event, half, key| Binding { event, half, name: String::new(), key, disabled: false, icpc: true, icdialog: false, icpcgui: false, icminigame: false };
        let mut map = KeyMap { bindings: vec![b(239, None, 68), b(280, Some('a'), 73), b(280, Some('b'), 69)] };
        map.apply_mapping(&[("Action239".into(), 56), ("action280B".into(), 20), ("Bogus".into(), 1)]);
        assert_eq!((map.key_of(239, None), map.key_of(280, Some('a')), map.key_of(280, Some('b'))), (Some(56), Some(73), Some(20)));
    }

    #[test]
    fn winit_keys() {
        use winit::keyboard::KeyCode as K;
        assert_eq!(winit_code(K::KeyR), Some(68));
        assert_eq!(winit_code(K::KeyW), Some(73));
        assert_eq!(winit_code(K::Space), Some(87));
        assert_eq!(winit_code(K::Tab), Some(30));
        assert_eq!(winit_code(K::Digit1), Some(77));
        assert_eq!(winit_code(K::KeyN), None);
    }

    /// keymap.2da in the install: each row's key code and its `character` name agree with
    /// KEY_NAMES, the scene's events are the ones handles, and the defaults are
    /// the game's (skipped without the install).
    #[test]
    fn the_install_s_keymap_agrees() {
        let game = std::path::Path::new(match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
        if !game.join("chitin.key").is_file() {
            eprintln!("skipped: no install");
            return;
        }
        let mut res = tsl_resman::ResMan::new(game);
        if res.add("HD0:CHITIN", tsl_resman::Kind::KeyFile, 0).is_err() {
            return;
        }
        let _ = res.add("OVERRIDE:", tsl_resman::Kind::Directory, 0);
        let bytes = res.read("keymap", tsl_formats::ResType::from_extension("2da").unwrap()).ok().flatten().expect("keymap.2da");
        let table = tsl_formats::twoda::TwoDA::parse(&bytes).unwrap();
        let mut checked = 0;
        for row in 0..table.rows() {
            let (Some(code), Some(name)) = (table.get(row, "language0").and_then(|v| v.trim().parse::<u32>().ok()), table.get(row, "character")) else { continue };
            // The disabled rows 246..249 name the keypad's 4, 6, 8, 2 (codes 14, 16, 18, 12)
            // like the digits; the table's own spelling differs for one arrow ("UP").
            if table.get(row, "disabled") == Some("1") {
                continue;
            }
            if let Some(known) = key_code(name.trim()) {
                assert_eq!(known, code, "row {row} {name}");
                checked += 1;
            }
        }
        assert!(checked >= 64, "{checked}");
        let map = KeyMap::new(&table, None);
        // SetEventDescriptions' table (event_table.rs) gives the scene the same events for every
        // key, the axes' halves included.
        let c2da = tsl_world::c2da::C2da::load(&bytes).unwrap();
        let mut events = crate::event_table::Table::default();
        crate::event_table::set_event_descriptions(&mut events, &crate::event_table::C2daKeymap(&c2da), &mut crate::event_table::IniText::default(), 0);
        let ported = KeyMap::from_table(&events, &table);
        for code in 0..256u32 {
            let mut a = map.scene_events(code);
            let mut b = ported.scene_events(code);
            a.sort_unstable();
            b.sort_unstable();
            assert_eq!(a, b, "key {code}");
        }
        let scene = |code| map.scene_events(code).into_iter().map(|(e, _)| e).collect::<Vec<_>>();
        assert_eq!(scene(68), vec![event::DEFAULT_ACTION]);
        assert_eq!(scene(55), vec![event::SELECT_NEXT]);
        assert_eq!(scene(67), vec![event::SELECT_PREV]);
        assert_eq!(scene(30), vec![event::CHANGE_CHAR]);
        assert_eq!(scene(72), vec![event::PARTY_ACTIVE]);
        assert_eq!(scene(63), vec![event::EQUIP + 6]);
        assert_eq!(scene(87), vec![event::PAUSE]);
        assert_eq!(scene(73), vec![event::ACTION_UP_DOWN]);
        assert_eq!(scene(51), vec![event::CAMERA_ROTATE]);
        assert_eq!(map.key_of(event::ACTION_LEFT_RIGHT, Some('a')), Some(76));
    }

    // --- DoPassiveSelection, UpdateCombatMode, the activations' frames ------------------------

    const INV: u32 = crate::pick::INVALID;

    fn entry(id: u32, hostile: bool) -> PassiveEntry {
        PassiveEntry { id, creature: true, hostile, trigger: None }
    }

    /// A world where every object exists, the given ones are hostile, `blind` ones are out of
    /// sight and `down` ones are dead creatures.
    fn run(st: &mut Passive, list: &[PassiveEntry], cone: &[u32], target: u32, combat: bool, paused: bool, blind: &[u32], down: &[u32], dt: f32) -> Passed {
        let hostile_ids: Vec<u32> = list.iter().filter(|e| e.hostile).map(|e| e.id).collect();
        let exists = |id: u32| id != INV;
        let hostile = |id: u32| hostile_ids.contains(&id);
        let down = |id: u32| (id != INV).then(|| down.contains(&id));
        let mut sight = |id: u32| !blind.contains(&id);
        let options = Autopause { enemy_sighted: true, ..Default::default() };
        let mut w = PassiveWorld { exists: &exists, hostile: &hostile, down: &down, sight: &mut sight };
        passive_selection(st, list, cone, target, combat, paused, false, &options, dt, &mut w)
    }

    /// The first hostile in sight becomes the target with the Enemy Sighted pause (out of combat
    /// mode), not again while the 10 s memory lasts; the memory ends on the
    /// frame after its timer goes below 0. Paused, nothing is auto-targeted.
    #[test]
    fn an_enemy_sighted_is_targeted_once() {
        let mut st = Passive::default();
        let list = [entry(1, false), entry(2, true), entry(3, true)];
        let p = run(&mut st, &list, &[1], INV, false, false, &[], &[], 0.1);
        assert_eq!((p.target, p.autopause, p.sighted, p.tutorial), (2, Some(autopause::ENEMY_SIGHTED), true, true));
        assert!(st.enemy_seen && st.enemy_timer == 10.0);
        // The player picks the friendly 1: kept (listed), no new sighting while the memory lasts.
        let p = run(&mut st, &list, &[1], 1, false, false, &[], &[], 0.1);
        assert_eq!((p.target, p.autopause), (1, None));
        // Out of sight 10 s: the timer counts down from 10 and, once below 0, the memory goes.
        let mut st2 = Passive { enemy_seen: true, enemy_timer: 0.05, ..Default::default() };
        let p = run(&mut st2, &list, &[1], 1, false, false, &[2, 3], &[], 0.1);
        assert!(st2.enemy_seen && st2.enemy_timer < 0.0 && p.autopause.is_none());
        let p = run(&mut st2, &list, &[1], 1, false, false, &[2, 3], &[], 0.1);
        assert!(!st2.enemy_seen && p.autopause.is_none());
        let p = run(&mut st2, &list, &[1], 1, false, false, &[], &[], 0.1);
        assert_eq!((p.target, p.autopause), (2, Some(autopause::ENEMY_SIGHTED)));
        // In combat mode the sighting targets but doesn't pause; paused, it doesn't target.
        let mut st3 = Passive::default();
        assert_eq!(run(&mut st3, &list, &[1], INV, true, false, &[], &[], 0.1).autopause, None);
        let mut st4 = Passive::default();
        let p = run(&mut st4, &list, &[1], INV, false, true, &[], &[], 0.1);
        assert_eq!((p.target, p.autopause), (1, None));
        assert!(st4.enemy_seen);
    }

    /// A listed target stays; out of sight it stays under 1 s, then the cone's first in
    /// sight takes over; an unlisted one goes at once; nothing in sight in the cone: INVALID.
    #[test]
    fn the_target_is_kept_or_replaced_from_the_cone() {
        let mut st = Passive::default();
        let list = [entry(5, false), entry(6, false)];
        assert_eq!(run(&mut st, &list, &[6, 5], 5, false, false, &[], &[], 0.1).target, 5);
        for _ in 0..9 {
            assert_eq!(run(&mut st, &list, &[6, 5], 5, false, false, &[5], &[], 0.1).target, 5);
        }
        assert_eq!(run(&mut st, &list, &[6, 5], 5, false, false, &[5], &[], 0.15).target, 6);
        assert_eq!(st.unseen, 0.0);
        assert_eq!(run(&mut st, &list, &[6, 5], 9, false, false, &[], &[], 0.1).target, 6);
        let p = run(&mut st, &list, &[6], 9, false, false, &[6], &[], 0.1);
        assert_eq!((p.target, p.indicate), (INV, None));
    }

    #[test]
    fn the_indicate_call_keeps_the_games_arguments() {
        let ind = |object, look, sighted| Some(Indicate { object, look, sighted });
        // An enemy sighted: chosen in step 3, kept in sight in step 5: (2, 1, 1).
        let mut st = Passive::default();
        let list = [entry(1, false), entry(2, true)];
        assert_eq!(run(&mut st, &list, &[1], INV, false, false, &[], &[], 0.1).indicate, ind(2, true, true));
        // The same target kept the next frame: (2, 0, 0).
        assert_eq!(run(&mut st, &list, &[1], 2, false, false, &[], &[], 0.1).indicate, ind(2, false, false));
        // Kept out of sight under 1 s: (2, 0, 0).
        assert_eq!(run(&mut st, &list, &[1], 2, false, false, &[2], &[], 0.1).indicate, ind(2, false, false));
        // A new target from the cone (the old one unlisted): (1, 1, 0).
        let mut st = Passive { enemy_seen: true, enemy_timer: 10.0, ..Default::default() };
        assert_eq!(run(&mut st, &list, &[1], 9, false, false, &[], &[], 0.1).indicate, ind(1, true, false));
        // SetLastTarget(2, 1) from the server: the kept target's call looks (2, 1, 0), once.
        let mut target = 1;
        st.set_last_target(&mut target, 2, 1);
        assert!(st.keep_flag && target == 2);
        assert_eq!(run(&mut st, &list, &[1], target, false, false, &[], &[], 0.1).indicate, ind(2, true, false));
        assert!(!st.keep_flag);
        assert_eq!(run(&mut st, &list, &[1], target, false, false, &[], &[], 0.1).indicate, ind(2, false, false));
        // The same target again, or flag 0: the bit stays clear (and a set bit is cleared).
        st.set_last_target(&mut target, 2, 1);
        assert!(!st.keep_flag);
        st.keep_flag = true;
        st.set_last_target(&mut target, 1, 0);
        assert!(!st.keep_flag && target == 1);
        st.set_last_target(&mut target, 2, 3);
        assert!(st.keep_flag);
    }

    #[test]
    fn set_auto_paused_gates() {
        let mut a = AutoPaused::default();
        assert_eq!(a.set(true, 1, false, false), Some(PauseCall::Pause(1)));
        assert!(a.on);
        // Already on: nothing (the bit equals the request).
        assert_eq!(a.set(true, 8, false, false), None);
        // Off: the bit cleared; SetPausedByCombat(0) only if paused by combat.
        assert_eq!(a.set(false, 0, true, false), Some(PauseCall::Unpause));
        assert!(!a.on);
        assert_eq!(a.set(false, 0, true, false), None);
        a.on = true;
        assert_eq!(a.set(false, 0, false, false), None);
        assert!(!a.on);
        // Paused by combat, or paused some other way: no pause, the bit stays clear.
        assert_eq!(a.set(true, 1, true, false), None);
        assert_eq!(a.set(true, 1, false, true), None);
        assert!(!a.on);
        // Reason 9: once per 2 s.
        assert_eq!(a.set(true, 9, false, false), Some(PauseCall::Pause(9)));
        assert_eq!(a.cooldown, 2.0);
        a.on = false;
        assert_eq!(a.set(true, 9, false, false), None);
        assert!(!a.on);
        assert_eq!(a.set(true, 8, false, false), Some(PauseCall::Pause(8)));
        // During the hold: the pause waits 1 s with its reason; DoPassiveSelection sees it.
        let mut a = AutoPaused::default();
        a.arm_hold();
        assert_eq!(a.hold, 5.0);
        assert_eq!(a.set(true, 8, false, false), None);
        assert_eq!((a.on, a.hold, a.delay, a.reason), (false, 0.0, 1.0, 8));
        assert!(a.waiting());
        // doesn't re-arm while it waits.
        a.arm_hold();
        assert_eq!(a.hold, 0.0);
    }

    /// MainLoop's block: the waiting pause fires once its second is over, out of combat
    /// mode, as SetAutoPaused(1, 1) (the second call, with the stored reason, finds the bit set)
    /// in combat mode it is dropped and the reason stays (auto-targeting stays off). The hold
    /// counts down only while nothing waits; the cooldown always.
    #[test]
    fn the_delayed_auto_pause() {
        // As SetAutoPaused leaves it during the hold: = 1, = 0, the reason.
        let mut a = AutoPaused { delay: 1.0, reason: 8, cooldown: 1.0, ..Default::default() };
        assert_eq!(a.tick(0.5, false, false, false), vec![]);
        assert_eq!((a.delay, a.cooldown), (0.5, 0.5));
        assert_eq!(a.tick(0.5, false, false, false), vec![PauseCall::Pause(1)]);
        assert!(a.on && !a.waiting());
        assert_eq!(a.cooldown, 0.0);
        // Nothing waits: the hold counts down.
        a.arm_hold();
        assert_eq!(a.tick(0.5, false, false, false), vec![]);
        assert_eq!(a.hold, 4.5);
        // In combat mode when the second is over: nothing, the reason kept.
        let mut a = AutoPaused { delay: 0.25, reason: 0xb, ..Default::default() };
        assert_eq!(a.tick(0.5, true, false, false), vec![]);
        assert!(!a.on && a.waiting() && a.delay < 0.0);
        // Later frames don't fire it.
        assert_eq!(a.tick(0.5, false, false, false), vec![]);
        assert!(a.waiting());
        // A pending pause stops the auto-targeting.
        let mut st = Passive::default();
        let list = [entry(1, false), entry(2, true)];
        let hostile = |id: u32| id == 2;
        let exists = |id: u32| id != INV;
        let down = |_: u32| None;
        let mut sight = |_: u32| true;
        let options = Autopause { enemy_sighted: true, ..Default::default() };
        let mut w = PassiveWorld { exists: &exists, hostile: &hostile, down: &down, sight: &mut sight };
        let p = passive_selection(&mut st, &list, &[1], INV, false, false, a.waiting(), &options, 0.1, &mut w);
        assert_eq!((p.target, p.autopause, p.sighted), (1, None, false));
    }

    /// In combat mode with a hostile listed: the cone's first hostile in sight, else the list's
    /// first hostile in sight, else the cone's first non-hostile even out of sight; a dead
    /// target (gone from the list) is kept 1.5 s.
    #[test]
    fn combat_mode_prefers_the_hostiles() {
        let mut st = Passive { enemy_seen: true, enemy_timer: 10.0, ..Default::default() };
        let list = [entry(1, false), entry(2, true), entry(3, true)];
        assert_eq!(run(&mut st, &list, &[1, 3], INV, true, false, &[], &[], 0.1).target, 3);
        assert_eq!(run(&mut st, &list, &[1], INV, true, false, &[], &[], 0.1).target, 2);
        assert_eq!(run(&mut st, &list, &[1], INV, true, false, &[1, 2, 3], &[], 0.1).target, 1);
        // Target 9 died (not listed): kept 1.5 s while a hostile is listed.
        let mut st = Passive { enemy_seen: true, enemy_timer: 10.0, ..Default::default() };
        assert_eq!(run(&mut st, &list, &[1], 9, true, false, &[], &[9], 0.1).target, 9);
        assert_eq!(st.dead_keep, 1.5);
        for _ in 0..13 {
            assert_eq!(run(&mut st, &list, &[1], 9, true, false, &[], &[9], 0.1).target, 9);
        }
        assert_eq!(run(&mut st, &list, &[1], 9, true, false, &[], &[9], 0.2).target, 2);
        // Out of combat mode it isn't kept.
        let mut st = Passive { enemy_seen: true, enemy_timer: 10.0, ..Default::default() };
        assert_eq!(run(&mut st, &list, &[1], 9, false, false, &[], &[9], 0.1).target, 1);
    }

    /// UpdateCombatMode: a member out of combat mode turns it on for a live last attack target or
    /// a live second target (not itself); in it, it stays for a hostile creature target, a locked
    /// door or placeable target, a live target, or a live unless that is a friendly
    /// creature; member 0 waits for the dead target's 1.5 s.
    #[test]
    fn update_combat_mode_rules() {
        let m = |id, combat_mode, l, s, d, target| MemberCombat { id, combat_mode, last_attack_target: l, second_target: s, attacker_when_down: d, target };
        let dead = |id: u32| match id {
            10 | 11 | 12 => Some(false),
            13 => Some(true),
            _ => None,
        };
        let hostile_creature = |id: u32| match id {
            10 => Some(true),
            11 => Some(false),
            _ => None,
        };
        let locked = |id: u32| id == 20;
        let w = CombatWorld { dead: &dead, hostile_creature: &hostile_creature, locked: &locked };
        let members = [m(1, false, 10, INV, INV, INV), m(2, false, 13, 2, INV, INV), m(3, false, 13, 12, INV, INV)];
        assert_eq!(update_combat_mode(&members, 0.0, &w), (vec![true, false, true], false));
        let members = [
            m(1, true, INV, INV, INV, 10),
            m(2, true, INV, INV, INV, 20),
            m(3, true, INV, INV, 11, INV),
            m(4, true, INV, INV, 12, INV),
            m(5, true, 13, INV, INV, INV),
        ];
        assert_eq!(update_combat_mode(&members, 0.0, &w), (vec![true, true, false, true, false], true));
        // Member 0 holds while runs.
        assert_eq!(update_combat_mode(&[m(1, true, INV, INV, INV, INV)], 0.5, &w), (vec![true], false));
        assert_eq!(update_combat_mode(&[m(1, true, INV, INV, INV, INV)], 0.0, &w), (vec![false], true));
    }

    /// CClientOptions' [Autopause Options] bits from an ini's text. The install's own swkotor2.ini is
    /// only parsed: its values are the player's settings (a live batch's test window turns Enemy
    /// Sighted off while it runs), not something to assert.
    #[test]
    fn the_autopause_options() {
        let a = Autopause::from_ini("[Autopause Options]\nEnd Of Combat Round=0\nMine Sighted=0\nEnemy Sighted=1\nParty Killed=1\nAction Menu=3\nNew Target Selected=2\n[Other]\nEnemy Sighted=0\n");
        assert_eq!(a, Autopause { end_of_round: false, enemy_sighted: true, mine_sighted: false, party_killed: true, action_menu: true, new_target: false });
        let Some(game) = crate::steam_install() else { return };
        let Ok(ini) = std::fs::read_to_string(game.join("swkotor2.ini")) else { return };
        let _ = Autopause::from_ini(&ini);
    }

    #[test]
    fn the_activation_frames() {
        assert_eq!(attack_frame(3, 8), vec![0x70, 6, 2, 3, 0, 0, 0, 8, 0]);
        assert_eq!(cast_frame(0x1c, 1, 0x46f), vec![0x70, 6, 0x12, 0x1c, 0, 0, 0, 1, 0, 0, 1, 0x6f, 4, 0, 0]);
        let f = use_item_frame(0x55, 0x7ffffff9, [0.0; 3]);
        assert_eq!(f, vec![0x70, 6, 9, 0x55, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0xf9, 0xff, 0xff, 0x7f, 0, 0, 0, 0]);
        let f = use_item_frame(0x55, 3, [1.0, 2.0, 0.5]);
        assert_eq!(f.len(), 3 + 4 + 1 + 4 + 1 + 4 + 4 + 4 + 12);
        assert_eq!(&f[f.len() - 12..], &[1.0f32.to_le_bytes(), 2.0f32.to_le_bytes(), 0.5f32.to_le_bytes()].concat()[..]);
        // A Jedi Guardian (3) in slot 1 behind a Soldier (0): slot 1; no Force class: none; Wookiee
        // Rage and the droid spells cast as slot 0.
        assert_eq!(cast_class_slot(0x1c, [Some(0), Some(3)]), Some(1));
        assert_eq!(cast_class_slot(0x1c, [Some(0xe), None]), Some(0));
        assert_eq!(cast_class_slot(0x1c, [Some(0), Some(1)]), None);
        assert_eq!(cast_class_slot(0x110, [Some(0), None]), Some(0));
    }
}
