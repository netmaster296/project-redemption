use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{control, label, manager, panel};
use tsl_gui::world::{Mem, Res, World};

use crate::gui::ResHost;
use crate::gui_dialog::{self, Player, StandaloneTokens, TokenTable};
use crate::gui_menu::{self, Panel};

/// The thirteen rows' tags, in the constructor's order (LBL_x and LBL_x_DESC).
pub const ROWS: [&str; 13] = [
    "JOURNAL",
    "CREDITS",
    "XP",
    "STEALTH",
    "DARKSIDE",
    "LIGHTSIDE",
    "NETSHIFT",
    "RECEIVED",
    "LOST",
    "INFLUENCE_RECV",
    "INFLUENCE_LOST",
    "MAX_FP_GAINED",
    "MAX_FP_LOST",
];

/// The constructor's loads: for each row its label and its description, then BTN_OK, all added.
pub fn loads() -> Vec<(String, u32)> {
    let mut out = Vec::new();
    for r in ROWS {
        out.push((format!("LBL_{r}"), 1));
        out.push((format!("LBL_{r}_DESC"), 1));
    }
    out.push(("BTN_OK".to_string(), 1));
    out
}

pub const F_PENDING: u32 = 0x001;
pub const F_SOUND_PENDING: u32 = 0x002;
pub const F_RECEIVED: u32 = 0x004;
pub const F_LOST: u32 = 0x008;
pub const F_JOURNAL: u32 = 0x010;
pub const F_SOUND_C: u32 = 0x020;
pub const F_SOUND_D: u32 = 0x040;
pub const F_SOUND_E: u32 = 0x080;
pub const F_DARK_FX: u32 = 0x100;
pub const F_LIGHT_FX: u32 = 0x200;
pub const F_CREDITS_FLIPPED: u32 = 0x400;
/// Project Redemption Undivided Force alignment notice chime flag (bit 12, outside vanilla 0..11).
pub const F_UNDIVIDED_FX: u32 = 0x1000;
/// Project Redemption Faction Reputation Gained chime flag (bit 13, outside vanilla 0..11).
pub const F_REP_GAINED_FX: u32 = 0x2000;
/// Project Redemption Faction Reputation Lost chime flag (bit 14, outside vanilla 0..11).
pub const F_REP_LOST_FX: u32 = 0x4000;

/// The input events of virtual method that close the panel: accept, back and the two
/// of the gamepad.
pub const CLOSING_EVENTS: [u32; 4] = [0x27, 0x28, 0x2d, 0x2e];

/// The talk table strings the rows use.
pub mod text {
    pub const CREDITS_GAINED: u32 = 0xa5c5;
    pub const CREDITS_LOST: u32 = 0xa683;
    pub const CREDITS_FLIPPED: u32 = 0xbb3d;
    pub const XP: u32 = 0xa5c6;
    pub const STEALTH_XP: u32 = 0xa5c7;
    pub const NET_LIGHT: u32 = 0xbb3f;
    pub const NET_DARK: u32 = 0xbb3e;
    pub const RECEIVED: u32 = 0xa5ca;
    pub const INFLUENCE_GAINED: u32 = 0xbddf;
    pub const INFLUENCE_LOST: u32 = 0xbde0;
    /// The party members' names by bit of the influence masks (0 .. 11); bit 12 is never read.
    pub const MEMBERS: [u32; 13] = [0xbd07, 0x18e9d, 0xc130, 0xbd08, 0x18e9e, 0x6c76, 0x18ea0, 0x18ea1, 0x564f, 0xbd00, 0x18e9f, 0xbd09, 0x124bf];
    /// Canonical 12-faction display names indexed `0..=11` (locked 1:1 with `tsl_sim::faction_bridge::FactionId`).
    pub const FACTIONS: [&str; 12] = [
        "Telos Security Force",
        "The Exchange",
        "Ithorian Restoration Project",
        "Czerka Corporation",
        "Galactic Republic",
        "Onderon Royalists",
        "Onderon Separatists",
        "Mandalorians (Clan Ordo)",
        "Nar Shaddaa Refugees",
        "The Serroco",
        "The Hutts",
        "G0-T0's Shadow Network",
    ];
}

/// What the engine does beside the panel's own controls, in the order it does it.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// CSWGuiManager::PlayGuiSound(n).
    GuiSound(u32),
    /// effect on the leader (CGameEffect type 0x1e, integer 0x2336 (dark) or
    /// 0x2337 (light), applied to the server creature when it has an area), once per flag.
    Alignment { dark: bool },
    HudFlash(u8),
    /// : the journal asked for.
    RequestScreen(u8),
    /// The mouse put on the OK button.
    MouseTo(i32, i32),
    /// CSWGuiPanel::setToDestroy(0).
    Destroy,
    /// CClientExoApp::SetInputClass(a, b).
    InputClass(u32, u32),
    /// CSWGuiManager::PlayGuiSound(0) (the click).
    Click,
    /// : the script k_align_movie run.
    RunScript(&'static str),
    /// : the global boolean 000_Level_Dlg_Fired set.
    SetGlobalBool(&'static str),
    /// : the in-game GUI's summary switch off.
    SwitchOff,
    /// CClientExoApp::SetPausedByCombat(on, 6 or 0, 0).
    PausedByCombat(bool, u32),
    /// CSWGuiManager::AddPanel(panel, 1, 1).
    AddPanel,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub flags: u32,
    pub light: u8,
    pub dark: u8,
    /// Project Redemption Undivided Force alignment points (keeps 0..=100 Light/Dark alignment unchanged).
    pub undivided: u8,
    pub credits: i32,
    pub xp: i32,
    pub stealth_xp: i32,
    /// : events to let go by before counting again.
    pub hold: i32,
    pub influence_gained: u32,
    pub influence_lost: u32,
    /// Project Redemption 12-faction reputation gained bitmask (`bits 0..=11`, White Flag).
    pub rep_gained: u32,
    /// Project Redemption 12-faction reputation lost bitmask (`bits 0..=11`, Black Flag).
    pub rep_lost: u32,
    pub fp_gained: i32,
    pub fp_lost: i32,
    /// bit 0.
    pub was_paused: bool,
    pub shifted: bool,
    /// The in-game GUI's list of items received (CGuiInGame : the strings in the player's
    /// language), which row 7 joins.
    pub received: Vec<Vec<u8>>,
    /// Specific journal quest update lines shown in row 0 (`LBL_JOURNAL_DESC`) when present.
    pub journal_notes: Vec<String>,
}

/// The kinds of event of (CGuiInGame's AddStatusSummaryEvent).
pub mod event {
    pub const JOURNAL: u8 = 0;
    pub const CREDITS: u8 = 1;
    pub const XP: u8 = 2;
    pub const STEALTH_XP: u8 = 3;
    pub const LIGHT_SIDE: u8 = 4;
    pub const DARK_SIDE: u8 = 5;
    /// Project Redemption Undivided Force Points Gained (purple amethyst medallion on row 6).
    pub const UNDIVIDED: u8 = 6;
    pub const RECEIVED: u8 = 7;
    pub const LOST: u8 = 8;
    pub const INFLUENCE_GAINED: u8 = 9;
    pub const INFLUENCE_LOST: u8 = 10;
    pub const FP_GAINED: u8 = 0xb;
    pub const FP_LOST: u8 = 0xc;
    /// Project Redemption faction reputation gained (White Flag `pr_rep_flag_pos`, value = faction index `0..=11`).
    pub const REP_GAINED: u8 = tsl_sim::server::SUMMARY_EVENT_REP_GAINED;
    /// Project Redemption faction reputation lost (Black Flag `pr_rep_flag_neg`, value = faction index `0..=11`).
    pub const REP_LOST: u8 = tsl_sim::server::SUMMARY_EVENT_REP_LOST;
    pub const SOUND_C: u8 = 100;
    pub const SOUND_D: u8 = 0x65;
    pub const SOUND_E: u8 = 0x66;
}

impl Summary {
    /// : while the hold count is above 0 it is counted down
    /// instead and nothing is added.
    pub fn add_event(&mut self, kind: u8, value: u32) {
        if self.hold >= 1 {
            self.hold -= 1;
            return;
        }
        match kind {
            event::JOURNAL => self.flags |= F_JOURNAL | F_PENDING,
            event::CREDITS => self.add_credits(value as i32),
            event::XP => {
                if value != 0 {
                    self.xp = self.xp.wrapping_add(value as i32);
                    self.flags |= F_PENDING;
                }
            }
            event::STEALTH_XP => {
                if value != 0 {
                    self.stealth_xp = self.stealth_xp.wrapping_add(value as i32);
                    self.flags |= F_PENDING;
                }
            }
            event::LIGHT_SIDE | event::DARK_SIDE => self.add_alignment(value as u8 as i8),
            event::UNDIVIDED => self.add_undivided(value as u8),
            event::RECEIVED => self.flags |= F_RECEIVED | F_PENDING,
            event::LOST => self.flags |= F_LOST | F_PENDING,
            event::INFLUENCE_GAINED => self.add_influence_gained(value as u8),
            event::INFLUENCE_LOST => self.add_influence_lost(value as u8),
            event::FP_GAINED => self.add_fp_gained(value as i32),
            event::FP_LOST => self.add_fp_lost(value as i32),
            event::REP_GAINED => self.add_rep_gained(value as u8),
            event::REP_LOST => self.add_rep_lost(value as u8),
            event::SOUND_C => self.flags |= F_SOUND_C | F_SOUND_PENDING,
            event::SOUND_D => self.flags |= F_SOUND_D | F_SOUND_PENDING,
            event::SOUND_E => self.flags |= F_SOUND_E | F_SOUND_PENDING,
            _ => {}
        }
    }

    /// : the light side gains the positive ones, the dark side the
    /// negative ones' magnitude; flags 0x100 and 0x200 follow which is
    /// ahead, both off when they are level (and the sound flag off when no sound waits).
    pub fn add_alignment(&mut self, points: i8) {
        if points == 0 {
            return;
        }
        if points < 1 {
            self.dark = self.dark.wrapping_sub(points as u8);
        } else {
            self.light = self.light.wrapping_add(points as u8);
        }
        if self.light == self.dark {
            self.flags &= !F_LIGHT_FX;
            self.flags &= !F_DARK_FX;
            if self.flags & F_SOUND_C == 0 && self.flags & F_SOUND_D == 0 && self.flags & F_SOUND_E == 0 {
                self.flags &= !F_SOUND_PENDING;
            }
        } else if self.dark < self.light {
            self.flags |= F_LIGHT_FX;
            self.flags &= !F_DARK_FX;
            self.flags |= F_SOUND_PENDING;
        } else {
            self.flags &= !F_LIGHT_FX;
            self.flags |= F_DARK_FX;
            self.flags |= F_SOUND_PENDING;
        }
        self.flags |= F_PENDING;
    }

    /// Project Redemption Undivided Points Gained: queues the purple Force icon row (`LBL_NETSHIFT`)
    /// and Force alignment chime without touching the Light/Dark shift counters.
    pub fn add_undivided(&mut self, points: u8) {
        if points == 0 {
            return;
        }
        self.undivided = self.undivided.saturating_add(points);
        self.flags |= F_UNDIVIDED_FX | F_PENDING | F_SOUND_PENDING;
    }

    /// : a change of sign marks the credits flipped (0x400).
    pub fn add_credits(&mut self, delta: i32) {
        if delta != 0 {
            if (self.credits > 0 && delta < 0) || (self.credits < 0 && delta > 0) {
                self.flags |= F_CREDITS_FLIPPED;
            }
            self.credits = self.credits.wrapping_add(delta);
            self.flags |= F_PENDING;
        }
    }

    pub fn add_influence_gained(&mut self, member: u8) {
        self.influence_gained |= 1u32 << (member & 0x1f);
        self.flags |= F_PENDING;
    }

    pub fn add_influence_lost(&mut self, member: u8) {
        self.influence_lost |= 1u32 << (member & 0x1f);
        self.flags |= F_PENDING;
    }

    /// Project Redemption: records a positive faction standing shift for canonical faction `0..=11`
    /// (White Flag `pr_rep_flag_pos` row + clean notification chime).
    pub fn add_rep_gained(&mut self, faction: u8) {
        if usize::from(faction) < text::FACTIONS.len() {
            self.rep_gained |= 1u32 << faction;
            self.flags |= F_REP_GAINED_FX | F_PENDING | F_SOUND_PENDING;
        }
    }

    /// Project Redemption: records a negative faction standing shift for canonical faction `0..=11`
    /// (Black Flag `pr_rep_flag_neg` row + distinct lower-register notice chime).
    pub fn add_rep_lost(&mut self, faction: u8) {
        if usize::from(faction) < text::FACTIONS.len() {
            self.rep_lost |= 1u32 << faction;
            self.flags |= F_REP_LOST_FX | F_PENDING | F_SOUND_PENDING;
        }
    }

    pub fn add_fp_gained(&mut self, points: i32) {
        self.fp_gained = self.fp_gained.wrapping_add(points);
        self.flags |= F_PENDING;
    }

    pub fn add_fp_lost(&mut self, points: i32) {
        self.fp_lost = self.fp_lost.wrapping_add(points);
        self.flags |= F_PENDING;
    }

    /// CGuiInGame::GetPendingStatusSummary: bit 0 or bit 1.
    pub fn pending(&self) -> bool {
        self.flags & (F_PENDING | F_SOUND_PENDING) != 0
    }

    /// : flags 0-9 and 10 off, the numbers, the masks and the points 0 (the hold
    /// count, the paused flag, the alignment flag and the received items stay).
    pub fn clear(&mut self) {
        self.flags &= !(F_PENDING
            | F_SOUND_PENDING
            | F_RECEIVED
            | F_LOST
            | F_JOURNAL
            | F_SOUND_C
            | F_SOUND_D
            | F_SOUND_E
            | F_LIGHT_FX
            | F_DARK_FX
            | F_UNDIVIDED_FX
            | F_REP_GAINED_FX
            | F_REP_LOST_FX);
        self.credits = 0;
        self.flags &= !F_CREDITS_FLIPPED;
        self.light = 0;
        self.dark = 0;
        self.undivided = 0;
        self.xp = 0;
        self.stealth_xp = 0;
        self.influence_gained = 0;
        self.influence_lost = 0;
        self.rep_gained = 0;
        self.rep_lost = 0;
        self.fp_gained = 0;
        self.fp_lost = 0;
        self.journal_notes.clear();
    }

    /// : the three GUI sounds the flags ask for, then the two alignment effects
    /// (sound 0x11 and 0x12 and the effect on the leader when it has an area, the flag cleared).
    pub fn flush_sounds(&mut self, leader_in_area: bool) -> Vec<Effect> {
        let mut out = Vec::new();
        for (flag, sound) in [(F_SOUND_C, 0xc), (F_SOUND_D, 0xd), (F_SOUND_E, 0xe)] {
            if self.flags & flag != 0 {
                out.push(Effect::GuiSound(sound));
            }
        }
        if self.flags & F_DARK_FX != 0 {
            out.push(Effect::GuiSound(0x11));
            self.flags &= !F_DARK_FX;
            if leader_in_area {
                out.push(Effect::Alignment { dark: true });
            }
        }
        if self.flags & F_LIGHT_FX != 0 {
            out.push(Effect::GuiSound(0x12));
            self.flags &= !F_LIGHT_FX;
            if leader_in_area {
                out.push(Effect::Alignment { dark: false });
            }
        }
        if self.flags & F_UNDIVIDED_FX != 0 {
            out.push(Effect::GuiSound(0x12));
            self.flags &= !F_UNDIVIDED_FX;
        }
        if self.flags & F_REP_GAINED_FX != 0 {
            if self.flags & F_SOUND_D == 0 {
                out.push(Effect::GuiSound(0xd));
            }
            self.flags &= !F_REP_GAINED_FX;
        }
        if self.flags & F_REP_LOST_FX != 0 {
            if self.flags & F_SOUND_E == 0 {
                out.push(Effect::GuiSound(0xe));
            }
            self.flags &= !F_REP_LOST_FX;
        }
        out
    }

    /// Whether row `i` has something to show, as reads it (row 6 is never flushed).
    fn flush_row(&self, i: usize) -> bool {
        match i {
            0 => self.flags & F_JOURNAL != 0,
            1 => self.credits != 0,
            2 => self.xp != 0,
            3 => self.stealth_xp != 0,
            4 => self.light < self.dark,
            5 => self.dark < self.light,
            7 => self.flags & F_RECEIVED != 0,
            8 => self.flags & F_LOST != 0,
            9 => self.influence_gained != 0,
            10 => self.influence_lost != 0,
            11 => self.fp_gained != 0,
            12 => self.fp_lost != 0,
            _ => false,
        }
    }

    /// : the pending rows flushed without the panel (the sounds, the HUD's flash for
    /// each row with something, the numbers cleared).
    pub fn flush(&mut self, leader_in_area: bool) -> Vec<Effect> {
        let mut out = self.flush_sounds(leader_in_area);
        for i in 0..13 {
            if self.flush_row(i) {
                out.push(Effect::HudFlash(i as u8));
            }
        }
        self.clear();
        out
    }
}

/// What the screen asks of the rest of the game when it opens or closes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ctx {
    /// ClientOptions bit 5: the status summary option.
    pub option_on: bool,
    /// CGuiInGame or TogglePauseAtEndOfFrame: the game already paused.
    pub paused: bool,
    /// The leader's server creature has an area.
    pub leader_in_area: bool,
    /// CSWSCreatureStats::CanLevelUp for the leader.
    pub can_level_up: bool,
    /// The global boolean 000_Level_Dlg_Fired.
    pub level_dlg_fired: bool,
}

/// The talk table's strings as the rows ask for them.
pub trait Texts {
    /// CClientExoApp::GetGUIString(strref) with CUSTOM0 set to `custom0` first.
    fn gui_string(&mut self, strref: u32, custom0: Option<&str>) -> Vec<u8>;
    /// CTlkTable::ParseStr over `text` (the player's tokens).
    fn parse(&mut self, text: &[u8]) -> Vec<u8>;
}

/// `Texts` over the standalone's talk table and the player's tokens.
pub struct HostTexts<'a> {
    pub host: &'a mut ResHost,
    pub player: &'a Player,
    pub table: &'a TokenTable,
}

impl Texts for HostTexts<'_> {
    fn gui_string(&mut self, strref: u32, custom0: Option<&str>) -> Vec<u8> {
        let raw = self.host.talk(strref);
        let mut player = self.player.clone();
        if let Some(c) = custom0 {
            player.custom.insert(0, c.to_string());
        }
        let host = &mut *self.host;
        let talk = |s: u32| host.talk(s);
        let mut tokens = StandaloneTokens { player: &player, table: self.table, tlk: &talk };
        gui_dialog::substitute(&raw, &mut tokens)
    }

    fn parse(&mut self, text: &[u8]) -> Vec<u8> {
        let host = &mut *self.host;
        let talk = |s: u32| host.talk(s);
        let mut tokens = StandaloneTokens { player: self.player, table: self.table, tlk: &talk };
        gui_dialog::substitute(text, &mut tokens)
    }
}

/// Project Redemption unique alignment icon texture ResRefs (`pack/ui/pr_align_*.tga`, <= 16 ASCII bytes).
pub const ICON_ALIGN_LIGHT: &str = "pr_align_light";
pub const ICON_ALIGN_DARK: &str = "pr_align_dark";
pub const ICON_ALIGN_PURPLE: &str = "pr_align_purple";
/// Project Redemption White Flag (Rep Gained) and Black Flag (Rep Lost) icon ResRefs (`pack/ui/pr_rep_flag_*.tga`).
pub const ICON_REP_FLAG_POS: &str = "pr_rep_flag_pos";
pub const ICON_REP_FLAG_NEG: &str = "pr_rep_flag_neg";
/// Pure-white border fill tint so custom alignment and flag icons render at full saturation.
pub const ALIGN_ICON_TINT_WHITE: [f32; 3] = [1.0, 1.0, 1.0];
/// Crisp ivory-white label color for White Flag `Rep Gained` rows.
pub const REP_GAINED_TEXT_COLOR: [f32; 3] = [0.94, 0.97, 1.00];
/// Muted-crimson label color for Black Flag `Rep Lost` rows (readable on dark translucent panels).
pub const REP_LOST_TEXT_COLOR: [f32; 3] = [0.92, 0.42, 0.40];

/// One row as virtual method's switch settles it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// local_20: shown.
    pub show: bool,
    /// local_1c: the text is set (SetText and SetFontRename on the description).
    pub has_text: bool,
    pub text: Vec<u8>,
    /// local_2c: the HUD's flash.
    pub flash: bool,
    /// Row 6: the net shift label takes the fill image of this row's label (4 dark, 5 light).
    pub fill_from: Option<usize>,
    /// Optional explicit texture resref override for this row's icon
    /// (`"pr_align_light"`, `"pr_align_dark"`, `"pr_align_purple"`, `"pr_rep_flag_pos"`, `"pr_rep_flag_neg"`).
    pub fill_texture: Option<&'static str>,
    /// Optional explicit RGB text tint for custom Project Redemption summary rows.
    pub text_color: Option<[f32; 3]>,
}

impl Summary {
    /// virtual method's per-row switch: which rows show and what they say.
    pub fn row(&self, i: usize, texts: &mut dyn Texts) -> Row {
        let mut r = Row { flash: true, ..Row::default() };
        match i {
            0 => {
                r.show = self.flags & F_JOURNAL != 0;
                if r.show && !self.journal_notes.is_empty() {
                    r.has_text = true;
                    r.text = self.journal_notes.join("\n").into_bytes();
                }
            }
            1 => {
                r.show = self.credits != 0 || self.flags & F_CREDITS_FLIPPED != 0;
                if r.show {
                    r.has_text = true;
                    r.text = if self.credits < 0 {
                        texts.gui_string(text::CREDITS_LOST, Some(&self.credits.wrapping_neg().to_string()))
                    } else {
                        texts.gui_string(text::CREDITS_GAINED, Some(&self.credits.to_string()))
                    };
                    if self.flags & F_CREDITS_FLIPPED != 0 {
                        // `GetGUIString(0xbb3d) + text`.
                        let mut t = texts.gui_string(text::CREDITS_FLIPPED, None);
                        t.extend_from_slice(&r.text);
                        r.text = t;
                    }
                }
            }
            2 | 3 => {
                let (n, strref) = if i == 2 { (self.xp, text::XP) } else { (self.stealth_xp, text::STEALTH_XP) };
                r.show = n != 0;
                if r.show {
                    r.has_text = true;
                    r.text = texts.gui_string(strref, Some(&n.to_string()));
                }
            }
            4 => {
                r.show = self.dark != 0;
                r.flash = self.light < self.dark;
                if r.show {
                    r.fill_texture = Some(ICON_ALIGN_DARK);
                }
            }
            5 => {
                r.show = self.light != 0;
                r.flash = self.dark < self.light;
                if r.show {
                    r.fill_texture = Some(ICON_ALIGN_LIGHT);
                }
            }
            6 => {
                r.flash = false;
                if self.undivided != 0 {
                    r.show = true;
                    r.has_text = true;
                    r.text = b"Undivided Points Gained".to_vec();
                    r.fill_texture = Some(ICON_ALIGN_PURPLE);
                } else {
                    r.show = self.light != 0 && self.dark != 0 && self.light != self.dark;
                    if r.show {
                        r.has_text = true;
                        if self.dark < self.light {
                            r.text = texts.gui_string(text::NET_LIGHT, None);
                            r.fill_from = Some(5);
                            r.fill_texture = Some(ICON_ALIGN_LIGHT);
                        } else {
                            r.text = texts.gui_string(text::NET_DARK, None);
                            r.fill_from = Some(4);
                            r.fill_texture = Some(ICON_ALIGN_DARK);
                        }
                    }
                }
            }
            7 => {
                // Every received line and a new line, the whole parsed when it holds a token.
                let mut accum: Vec<u8> = Vec::new();
                for line in &self.received {
                    accum.extend_from_slice(line);
                    accum.push(b'\n');
                    if accum.contains(&b'<') || accum.contains(&b'{') {
                        accum = texts.parse(&accum);
                    }
                }
                r.show = !accum.is_empty();
                if r.show {
                    r.has_text = true;
                    r.text = texts.gui_string(text::RECEIVED, Some(&String::from_utf8_lossy(&accum)));
                }
            }
            8 => r.show = self.flags & F_LOST != 0,
            9 | 10 => {
                let mask = if i == 9 { self.influence_gained } else { self.influence_lost };
                let mut accum: Vec<u8> = Vec::new();
                for bit in 0..12 {
                    if mask >> bit & 1 != 0 {
                        let name = texts.gui_string(text::MEMBERS[bit], None);
                        if accum.is_empty() {
                            accum = name;
                        } else {
                            let mut joined = accum.clone();
                            joined.extend_from_slice(b", ");
                            joined.extend_from_slice(&name);
                            accum = joined;
                        }
                    }
                }
                r.show = !accum.is_empty();
                if r.show {
                    r.has_text = true;
                    let strref = if i == 9 { text::INFLUENCE_GAINED } else { text::INFLUENCE_LOST };
                    r.text = texts.gui_string(strref, Some(&String::from_utf8_lossy(&accum)));
                }
            }
            11 => r.show = self.fp_gained != 0,
            12 => r.show = self.fp_lost != 0,
            13 | 14 => {
                let gained = i == 13;
                let mask = if gained { self.rep_gained } else { self.rep_lost };
                let suffix = if gained { "Rep Gained" } else { "Rep Lost" };
                let lines: Vec<String> = (0..text::FACTIONS.len())
                    .filter(|&bit| (mask >> bit) & 1 != 0)
                    .map(|bit| format!("{}: {suffix}", text::FACTIONS[bit]))
                    .collect();
                r.flash = false;
                r.show = !lines.is_empty();
                if r.show {
                    r.has_text = true;
                    r.text = lines.join("\n").into_bytes();
                    r.fill_texture = Some(if gained { ICON_REP_FLAG_POS } else { ICON_REP_FLAG_NEG });
                    r.text_color = Some(if gained { REP_GAINED_TEXT_COLOR } else { REP_LOST_TEXT_COLOR });
                }
            }
            _ => {}
        }
        r
    }

    /// Individual stacked faction reputation rows appended below vanilla rows `0..13`:
    /// each shifted faction receives its own dedicated White Flag (`Rep Gained`) or
    /// Black Flag (`Rep Lost`) row in canonical `0..=11` order so multi-faction shifts
    /// in a single conversation stack crisply without crowding.
    pub fn reputation_rows(&self) -> Vec<Row> {
        let mut out = Vec::new();
        for (bit, name) in text::FACTIONS.iter().enumerate() {
            if (self.rep_gained >> bit) & 1 != 0 {
                out.push(Row {
                    show: true,
                    has_text: true,
                    text: format!("{name}: Rep Gained").into_bytes(),
                    flash: false,
                    fill_from: None,
                    fill_texture: Some(ICON_REP_FLAG_POS),
                    text_color: Some(REP_GAINED_TEXT_COLOR),
                });
            }
        }
        for (bit, name) in text::FACTIONS.iter().enumerate() {
            if (self.rep_lost >> bit) & 1 != 0 {
                out.push(Row {
                    show: true,
                    has_text: true,
                    text: format!("{name}: Rep Lost").into_bytes(),
                    flash: false,
                    fill_from: None,
                    fill_texture: Some(ICON_REP_FLAG_NEG),
                    text_color: Some(REP_LOST_TEXT_COLOR),
                });
            }
        }
        out
    }
}

/// The button extent's height in the constructor: `ftol(((scale - 1.0) * 0.1f + 1.0) * h)`.
pub fn ok_height(scale: f32, h: i32) -> i32 {
    gui_menu::ftol(((f64::from(scale) - 1.0) * 0.100_000_001_490_116_12 + 1.0) * f64::from(h))
}

/// The panel and the numbers it shows.
pub struct StatusSummary {
    pub p: Panel,
    pub data: Summary,
    /// Dynamically cloned `(icon_label, desc_label)` row pairs for stacked faction reputation flags
    /// (`LBL_REP_0` / `LBL_REP_0_DESC`, ...), pooled across repeated popups without leaking controls.
    rep_controls: Vec<(u32, u32)>,
    /// The effects of everything run, for the log and the caller.
    pub done: Vec<Effect>,
    /// Added to the manager and not yet closed.
    pub open: bool,
    /// The rows as the last layout settled them, for the log.
    pub rows: Vec<Row>,
    pub log: Vec<String>,
}

fn scale_of(w: &mut MemWorld<ResHost>) -> Res<f32> {
    let m = w.manager;
    Ok(gui_menu::gui_scale(i32::from(w.r16(m + manager::WIDTH)? as i16)))
}

fn f32_of(x: f64) -> f32 {
    x as f32
}

impl StatusSummary {
    /// The constructor: the loads, the OK button's height by the scale, its highlight
    /// flag off, the panel's coordinates marked as in pixels, the numbers cleared.
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<StatusSummary> {
        let loads = loads();
        let refs: Vec<(&str, u32)> = loads.iter().map(|(t, a)| (t.as_str(), *a)).collect();
        let p = gui_menu::build(w, "statussummary_p", &refs)?;
        let scale = scale_of(w)?;
        if let Some(ok) = p.get("BTN_OK") {
            let mut e = gui_menu::extent_of(w, ok + control::EXTENT)?;
            e[3] = ok_height(scale, e[3]);
            let at = gui_menu::put_extent(w, e)?;
            w.vcall(ok, gui_menu::V_SET_EXTENT, &[at])?;
            w.reset_scratch();
            gui_dialog::flag(w, ok, control::HIGHLIGHTS, false)?;
        }
        w.wbits(p.panel + panel::FLAGS, panel::SCALED, panel::SCALED)?;
        Ok(StatusSummary {
            p,
            data: Summary::default(),
            rep_controls: Vec::new(),
            done: Vec::new(),
            open: false,
            rows: Vec::new(),
            log: Vec::new(),
        })
    }

    fn row_controls(&self, i: usize) -> Option<(u32, u32)> {
        if i < ROWS.len() {
            Some((self.p.get(&format!("LBL_{}", ROWS[i]))?, self.p.get(&format!("LBL_{}_DESC", ROWS[i]))?))
        } else {
            self.rep_controls.get(i - ROWS.len()).copied()
        }
    }

    /// Lazily clones additional `(icon_lbl, desc_lbl)` pairs from `LBL_INFLUENCE_RECV` /
    /// `LBL_INFLUENCE_RECV_DESC` so stacked White/Black Flag reputation rows render alongside
    /// every vanilla row without ever colliding with companion influence rows.
    fn ensure_rep_row_controls(&mut self, w: &mut MemWorld<ResHost>, needed: usize) -> Res<()> {
        if needed <= self.rep_controls.len() {
            return Ok(());
        }
        let Some((proto_lbl, proto_desc)) = self.row_controls(9).or_else(|| self.row_controls(0)) else {
            return Ok(());
        };
        while self.rep_controls.len() < needed {
            let idx = self.rep_controls.len();
            let lbl = clone_summary_label(w, self.p.panel, proto_lbl)?;
            let desc = clone_summary_label(w, self.p.panel, proto_desc)?;
            self.p.controls.push((format!("LBL_REP_{idx}"), tsl_gui::snapshot::Class::Label, lbl));
            self.p.controls.push((format!("LBL_REP_{idx}_DESC"), tsl_gui::snapshot::Class::Label, desc));
            self.rep_controls.push((lbl, desc));
        }
        Ok(())
    }

    /// The rows for the numbers held, the strings from `texts` (settled before the layout, which
    /// needs the world the strings' host lives in). Vanilla rows occupy indices `0..13`; stacked
    /// White/Black Flag faction reputation rows follow at indices `13..`.
    pub fn settle(&self, texts: &mut dyn Texts) -> Vec<Row> {
        let mut out: Vec<Row> = (0..ROWS.len()).map(|i| self.data.row(i, texts)).collect();
        out.extend(self.data.reputation_rows());
        out
    }

    /// virtual method: the sounds, the alignment flag, then each row set and laid out
    /// down the panel, the panel centred and sized by them, the OK button under, the numbers
    /// cleared, the base OnPanelAdded, the journal request and the mouse on the button.
    pub fn added(&mut self, w: &mut MemWorld<ResHost>, rows: Vec<Row>, ctx: &Ctx) -> Res<Vec<Effect>> {
        let mut effects = self.data.flush_sounds(ctx.leader_in_area);
        if self.data.light != 0 || self.data.dark != 0 {
            self.data.shifted = true;
        }
        let scale = scale_of(w)?;
        // local_14 and local_24: the scale times 1.5 and times 1.8 (the constant is the float 1.8).
        let s15 = f32_of(f64::from(scale) * 1.5);
        let s18 = f32_of(f64::from(scale) * 1.799_999_952_316_284_2);
        let mut cy = gui_menu::ftol(10.0 * f64::from(s18));
        let mut maxw = gui_menu::ftol(150.0 * f64::from(s15));
        let mut journal = false;
        let extra_rep_rows = rows.len().saturating_sub(ROWS.len());
        self.ensure_rep_row_controls(w, extra_rep_rows)?;
        for &(lbl, desc) in self.rep_controls.iter().skip(extra_rep_rows) {
            gui_dialog::flag(w, lbl, control::VISIBLE, false)?;
            gui_dialog::flag(w, desc, control::VISIBLE, false)?;
        }
        self.rows.clear();
        for (i, row) in rows.into_iter().enumerate() {
            if i == 0 {
                journal = row.show;
            }
            let Some((lbl, desc)) = self.row_controls(i) else {
                self.rows.push(row);
                continue;
            };
            if !row.show {
                gui_dialog::flag(w, lbl, control::VISIBLE, false)?;
                gui_dialog::flag(w, desc, control::VISIBLE, false)?;
                self.rows.push(row);
                continue;
            }
            gui_dialog::flag(w, lbl, control::VISIBLE, true)?;
            gui_dialog::flag(w, desc, control::VISIBLE, true)?;
            let params = desc + label::TEXT + 0x18;
            if row.has_text {
                gui_menu::set_text_at(w, params, &row.text)?;
                w.tcall(F_SET_FONT_RENAME, params, &[])?;
                w.reset_scratch();
            }
            if let Some(text_col) = row.text_color {
                let _ = gui_menu::set_color_at(w, params, text_col);
                let _ = gui_menu::set_default_color_at(w, params, text_col);
            } else if i == 6 {
                let text_col = if self.data.undivided != 0 {
                    // Vivid royal amethyst purple for Undivided Points Gained!
                    [0.84, 0.44, 1.00]
                } else {
                    // Restore vanilla KOTOR II cyan-blue text color for Light/Dark net shift.
                    [0.10, 0.65, 0.92]
                };
                let _ = gui_menu::set_color_at(w, params, text_col);
                let _ = gui_menu::set_default_color_at(w, params, text_col);
            }
            let resolved_fill = row.fill_texture.and_then(|tex| {
                if w.host.texture(tex).is_some() {
                    Some(tex)
                } else if tex == ICON_ALIGN_PURPLE && w.host.texture("pr_iundiv").is_some() {
                    Some("pr_iundiv")
                } else {
                    None
                }
            });
            if let Some(tex) = resolved_fill {
                let r = w.scratch(16)?;
                w.write(r, &tsl_gui::funcs::draw::resref_of(tex.as_bytes()))?;
                let mine = lbl + label::BORDER + tsl_gui::obj::border::PARAMS;
                w.tcall(gui_menu::F_BORDER_SET_FILL, mine, &[r, 0])?;
                w.reset_scratch();
                // Keep icon fill tint pure white [1.0, 1.0, 1.0] so custom alignment icons
                // (`pr_align_light`, `pr_align_dark`, `pr_align_purple`) render at full saturation
                // without vanilla cyan/green GUI tinting!
                let col_addr = lbl + label::BORDER + tsl_gui::obj::border::COLOR;
                let _ = w.w32(col_addr, ALIGN_ICON_TINT_WHITE[0].to_bits());
                let _ = w.w32(col_addr + 4, ALIGN_ICON_TINT_WHITE[1].to_bits());
                let _ = w.w32(col_addr + 8, ALIGN_ICON_TINT_WHITE[2].to_bits());
            } else if let Some(from) = row.fill_from
                && let Some((src, _)) = self.row_controls(from)
            {
                // CSWGuiBorderParams::SetFillImage(this label's params, the source label's fill, 0).
                let mine = lbl + label::BORDER + tsl_gui::obj::border::PARAMS;
                let theirs = src + label::BORDER + tsl_gui::obj::border::PARAMS + tsl_gui::obj::border::P_FILL;
                w.tcall(gui_menu::F_BORDER_SET_FILL, mine, &[theirs, 0])?;
                w.reset_scratch();
            }
            // The icon: its extent (x as it is), y the running y, 32 by 32 scaled.
            let mut e = gui_menu::extent_of(w, lbl + control::EXTENT)?;
            e[1] = cy;
            e[2] = gui_menu::ftol(f64::from(0x20) * f64::from(scale));
            e[3] = gui_menu::ftol(f64::from(0x20) * f64::from(scale));
            set_extent(w, lbl, e)?;
            // The text: one pixel above the icon, 0x1f high (the received row, as tall as its
            // text), as wide as the text ideally is, the widest of them kept.
            let text = desc + label::TEXT;
            let mut e = gui_menu::extent_of(w, desc + control::EXTENT)?;
            e[1] = cy - 1;
            // Row 7 (RECEIVED) reads `V_IDEAL_HEIGHT`, which is already font-scaled; only the
            // fixed base height `0x1f` on other rows should be multiplied by `scale`.
            e[3] = if i == 7 { w.vcall(text, V_IDEAL_HEIGHT, &[])? as i32 } else { gui_menu::ftol(f64::from(0x1f) * f64::from(scale)) };
            let out = w.scratch(16)?;
            w.tcall(F_IDEAL_SIZE, text, &[out])?;
            e[2] = w.ri32(out + 8)?;
            w.reset_scratch();
            maxw = maxw.max(e[2]);
            set_extent(w, desc, e)?;
            let has_text = !gui_menu::text_of(w, tsl_gui::snapshot::Class::Label, desc).is_empty();
            if i == 7 {
                if has_text {
                    let wide = gui_menu::ftol(f64::from(s15) * 300.0);
                    if wide > maxw {
                        maxw = wide;
                    }
                    e[2] = maxw;
                    set_extent(w, desc, e)?;
                }
            } else if has_text {
                while maxw < 0x1b8 {
                    let ideal = w.vcall(text, V_IDEAL_HEIGHT, &[])? as i32;
                    let line = w.tcall(gui_menu::F_LINE_HEIGHT, text, &[])? as i32;
                    if ideal == line {
                        break;
                    }
                    maxw += gui_menu::ftol(f64::from(s15) * 20.0);
                    e[2] = maxw;
                    set_extent(w, desc, e)?;
                }
            }
            if row.flash {
                effects.push(Effect::HudFlash(i as u8));
            }
            if i == 7 {
                let h = w.vcall(text, V_IDEAL_HEIGHT, &[])? as i32;
                cy += h.max(0x25);
            } else {
                cy = gui_menu::ftol(f64::from(scale) * 37.0 + f64::from(cy));
            }
            self.rows.push(row);
        }
        // The panel: wide as the widest text with the first text's left and twenty (scaled) more,
        // as high as the rows and the button with twenty more, centred on the window.
        let ok = self.p.get("BTN_OK").unwrap_or(0);
        let okx = gui_menu::extent_of(w, ok + control::EXTENT)?;
        let first_x = match self.row_controls(0) {
            Some((_, d)) => gui_menu::extent_of(w, d + control::EXTENT)?[0],
            None => 0,
        };
        let height = cy + okx[3] + 0x14;
        let width = maxw + first_x + gui_menu::ftol(f64::from(s15) * 20.0 * f64::from(scale));
        let m = w.manager;
        let (mw, mh) = (i32::from(w.r16(m + manager::WIDTH)? as i16), i32::from(w.r16(m + manager::HEIGHT)? as i16));
        // Clamp panel size & origin to viewport `[0..mw, 0..mh]` so tall/ultrawide StatusSummary
        // modals never go negative and get culled invisible by `panel_draw` while trapping input.
        let panel_w = width.clamp(1, mw.max(1));
        let panel_h = height.clamp(1, mh.max(1));
        let panel_x = ((mw - panel_w) / 2).max(0);
        let panel_y = ((mh - panel_h) / 2).max(0);
        let at = gui_menu::put_extent(w, [panel_x, panel_y, panel_w, panel_h])?;
        w.tcall(F_SET_EXTENT, self.p.panel, &[at])?;
        w.reset_scratch();
        // The OK button: its y under the rows (clamped inside panel on overflow), centred on the panel.
        let mut b = okx;
        b[1] = if height > panel_h { (panel_h - b[3] - 6).max(0) } else { cy };
        b[0] = ((panel_w - b[2]) / 2).max(0);
        set_extent(w, ok, b)?;
        self.data.clear();
        w.tcall(F_PANEL_ADDED, self.p.panel, &[])?;
        w.reset_scratch();
        if journal {
            effects.push(Effect::RequestScreen(0xe));
        }
        let pe = gui_menu::extent_of(w, self.p.panel + panel::EXTENT)?;
        let bx = gui_menu::extent_of(w, ok + control::EXTENT)?;
        effects.push(Effect::MouseTo(bx[2] / 2 + pe[0] + bx[0], bx[3] / 2 + pe[1] + bx[1]));
        self.open = true;
        self.done.extend(effects.iter().cloned());
        self.log.push(format!("statussummary: {} rows, panel {width} x {height}", self.rows.iter().filter(|r| r.show).count()));
        Ok(effects)
    }

    /// virtual method: a press of accept, back or the two gamepad events closes the
    /// panel (destroyed, the input class back, the click, the align movie's script, the level up
    /// dialog's, the in-game GUI's switch off, the pause given back unless the game was paused
    /// already); every event then goes on to CSWGuiPanel::HandleInputEvent.
    pub fn input(&mut self, event: u32, pressed: bool, ctx: &Ctx) -> Vec<Effect> {
        let mut out = Vec::new();
        if pressed && CLOSING_EVENTS.contains(&event) {
            out.push(Effect::Destroy);
            out.push(Effect::InputClass(0, 1));
            out.push(Effect::Click);
            out.extend(align_movie());
            out.extend(level_dialog(ctx));
            out.push(Effect::SwitchOff);
            if !self.data.was_paused {
                out.push(Effect::PausedByCombat(false, 0));
            }
            self.open = false;
        }
        self.done.extend(out.iter().cloned());
        out
    }

    /// CGuiInGame::ShowStatusSummary: with something pending and the option on the
    /// panel is added (the pause noted, the game paused by combat 6, the input class 2)
    /// otherwise the scripts run and the pending rows are flushed without it.
    pub fn show(&mut self, ctx: &Ctx) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.data.flags & F_PENDING != 0 && ctx.option_on {
            self.data.was_paused = ctx.paused;
            out.push(Effect::PausedByCombat(true, 6));
            out.push(Effect::AddPanel);
            out.push(Effect::InputClass(2, 0));
        } else {
            out.extend(align_movie());
            out.extend(level_dialog(ctx));
            out.push(Effect::SwitchOff);
            out.extend(self.data.flush(ctx.leader_in_area));
        }
        self.done.extend(out.iter().cloned());
        out
    }
}

/// : the script k_align_movie.
pub fn align_movie() -> Vec<Effect> {
    vec![Effect::RunScript("k_align_movie")]
}

/// : when the leader can level up and 000_Level_Dlg_Fired is not set, the global is
/// set and k_level_dlg run.
pub fn level_dialog(ctx: &Ctx) -> Vec<Effect> {
    if ctx.leader_in_area && ctx.can_level_up && !ctx.level_dlg_fired {
        vec![Effect::SetGlobalBool("000_Level_Dlg_Fired"), Effect::RunScript("k_level_dlg")]
    } else {
        Vec::new()
    }
}

const F_SET_EXTENT: u32 = 0x0040_e980;
const F_SET_FONT_RENAME: u32 = 0x0041_6e10;
const F_IDEAL_SIZE: u32 = 0x0041_7910;
const F_PANEL_ADDED: u32 = 0x0040_f3c0;
/// CSWGuiText's GetIdealHeight.
const V_IDEAL_HEIGHT: u32 = 0x08;

fn set_extent(w: &mut MemWorld<ResHost>, c: u32, e: [i32; 4]) -> Res<()> {
    let at = gui_menu::put_extent(w, e)?;
    w.vcall(c, gui_menu::V_SET_EXTENT, &[at])?;
    w.reset_scratch();
    Ok(())
}

/// Clones a `statussummary_p` prototype label onto `panel`, preserving border fill-scaling flags
/// and initial x-alignment while starting hidden until `added()` lays it out.
fn clone_summary_label(w: &mut MemWorld<ResHost>, panel: u32, proto: u32) -> Res<u32> {
    let c = w.new_control(tsl_gui::snapshot::Class::Label)?;
    let ext = gui_menu::extent_of(w, proto + control::EXTENT)?;
    let at = gui_menu::put_extent(w, ext)?;
    w.vcall(c, gui_menu::V_INITIALIZE_LIKE, &[at, proto, 1f32.to_bits()])?;
    let proto_border_flags = w.r32(proto + label::BORDER + tsl_gui::obj::border::FLAGS)?;
    w.w32(c + label::BORDER + tsl_gui::obj::border::FLAGS, proto_border_flags)?;
    w.tcall(gui_menu::F_PANEL_ADD_CONTROL, panel, &[c])?;
    w.reset_scratch();
    gui_dialog::flag(w, c, control::VISIBLE, false)?;
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Strings as the talk table would give them: the strref and CUSTOM0 spelled out.
    struct Fake;

    impl Texts for Fake {
        fn gui_string(&mut self, strref: u32, custom0: Option<&str>) -> Vec<u8> {
            match custom0 {
                Some(c) => format!("[{strref:#x}:{c}]").into_bytes(),
                None => format!("[{strref:#x}]").into_bytes(),
            }
        }
        fn parse(&mut self, text: &[u8]) -> Vec<u8> {
            String::from_utf8_lossy(text).replace('<', "(").replace('>', ")").into_bytes()
        }
    }

    fn rows(s: &Summary) -> Vec<Row> {
        (0..13).map(|i| s.row(i, &mut Fake)).collect()
    }

    /// The constructor's loads: the 13 labels each followed by its description, then
    /// BTN_OK, in the order of its calls (LBL_JOURNAL, LBL_JOURNAL_DESC, LBL_CREDITS,...
    /// LBL_MAX_FP_LOST_DESC, BTN_OK).
    #[test]
    fn the_constructor_loads_in_its_order() {
        let l = loads();
        assert_eq!(l.len(), 27);
        assert_eq!(l[0].0, "LBL_JOURNAL");
        assert_eq!(l[1].0, "LBL_JOURNAL_DESC");
        assert_eq!(l[2].0, "LBL_CREDITS");
        assert_eq!(l[8].0, "LBL_DARKSIDE");
        assert_eq!(l[10].0, "LBL_LIGHTSIDE");
        assert_eq!(l[12].0, "LBL_NETSHIFT");
        assert_eq!(l[24].0, "LBL_MAX_FP_LOST");
        assert_eq!(l[25].0, "LBL_MAX_FP_LOST_DESC");
        assert_eq!(l[26].0, "BTN_OK");
        assert!(l.iter().all(|x| x.1 == 1));
    }

    /// switch: each kind's write and the pending flag; the hold count eats events.
    #[test]
    fn events_pile_up_as_the_in_game_gui_adds_them() {
        let mut s = Summary::default();
        s.add_event(event::XP, 150);
        s.add_event(event::XP, 50);
        assert_eq!((s.xp, s.flags), (200, F_PENDING));
        s.add_event(event::STEALTH_XP, 0);
        assert_eq!(s.stealth_xp, 0);
        s.add_event(event::JOURNAL, 0);
        assert_eq!(s.flags, F_PENDING | F_JOURNAL);
        s.add_event(event::RECEIVED, 0);
        s.add_event(event::LOST, 0);
        assert_eq!(s.flags & (F_RECEIVED | F_LOST), F_RECEIVED | F_LOST);
        s.add_event(event::INFLUENCE_GAINED, 3);
        s.add_event(event::INFLUENCE_LOST, 0x21);
        assert_eq!((s.influence_gained, s.influence_lost), (8, 2));
        s.add_event(event::FP_GAINED, 4);
        s.add_event(event::FP_LOST, 2);
        assert_eq!((s.fp_gained, s.fp_lost), (4, 2));
        // The sounds set their flag and the second pending bit only.
        let mut t = Summary::default();
        t.add_event(event::SOUND_C, 0);
        t.add_event(event::SOUND_D, 0);
        t.add_event(event::SOUND_E, 0);
        assert_eq!(t.flags, F_SOUND_C | F_SOUND_D | F_SOUND_E | F_SOUND_PENDING);
        assert!(t.pending());
        // Held events count down and add nothing.
        let mut h = Summary { hold: 2, ..Summary::default() };
        h.add_event(event::XP, 9);
        h.add_event(event::XP, 9);
        assert_eq!((h.xp, h.hold), (0, 0));
        h.add_event(event::XP, 9);
        assert_eq!(h.xp, 9);
    }

    /// : positive points to, negative to as `0x6d - points`; the flags
    /// 0x100 (dark behind: the light effect) and 0x200 follow, level clears both.
    #[test]
    fn alignment_points_pile_up_and_set_the_effect_flags() {
        let mut s = Summary::default();
        s.add_alignment(0);
        assert_eq!(s.flags, 0);
        s.add_alignment(3);
        assert_eq!((s.light, s.dark), (3, 0));
        assert_eq!(s.flags, F_LIGHT_FX | F_SOUND_PENDING | F_PENDING);
        s.add_alignment(-5);
        assert_eq!((s.light, s.dark), (3, 5));
        assert_eq!(s.flags, F_DARK_FX | F_SOUND_PENDING | F_PENDING);
        s.add_alignment(2);
        assert_eq!((s.light, s.dark), (5, 5));
        // Level: both effects off and, with no sound flag waiting, the second pending bit too.
        assert_eq!(s.flags, F_PENDING);
        // A sound flag keeps the second pending bit.
        let mut t = Summary { flags: F_SOUND_D | F_SOUND_PENDING, light: 1, dark: 0, ..Summary::default() };
        t.add_alignment(-1);
        assert_eq!(t.flags, F_SOUND_D | F_SOUND_PENDING | F_PENDING);
    }

    /// : the sign flipping sets 0x400.
    #[test]
    fn credits_flip_flag() {
        let mut s = Summary::default();
        s.add_credits(0);
        assert_eq!(s.flags, 0);
        s.add_credits(100);
        assert_eq!((s.credits, s.flags), (100, F_PENDING));
        s.add_credits(-30);
        assert_eq!((s.credits, s.flags), (70, F_PENDING | F_CREDITS_FLIPPED));
        let mut t = Summary { credits: -5, ..Summary::default() };
        t.add_credits(10);
        assert_eq!(t.flags, F_PENDING | F_CREDITS_FLIPPED);
    }

    /// virtual method's switch for the credits (case 1): shown for a non-zero number or the flipped
    /// flag, the string 0xa5c5 for a gain with CUSTOM0 the number, 0xa683 for a loss with its
    /// magnitude, and with the flag 0xbb3d put in front.
    #[test]
    fn the_credits_row_says_gain_or_loss() {
        let s = Summary { credits: 250, ..Summary::default() };
        let r = s.row(1, &mut Fake);
        assert!(r.show && r.has_text && r.flash);
        assert_eq!(r.text, b"[0xa5c5:250]");
        let s = Summary { credits: -75, ..Summary::default() };
        assert_eq!(s.row(1, &mut Fake).text, b"[0xa683:75]");
        let s = Summary { credits: 5, flags: F_CREDITS_FLIPPED, ..Summary::default() };
        assert_eq!(s.row(1, &mut Fake).text, b"[0xbb3d][0xa5c5:5]");
        let s = Summary { credits: 0, flags: F_CREDITS_FLIPPED, ..Summary::default() };
        let r = s.row(1, &mut Fake);
        assert!(r.show);
        assert_eq!(r.text, b"[0xbb3d][0xa5c5:0]");
        assert!(!Summary::default().row(1, &mut Fake).show);
    }

    /// Cases 2 and 3: the experience 0xa5c6 and the stealth experience 0xa5c7 with the number.
    #[test]
    fn the_experience_rows() {
        let s = Summary { xp: 300, stealth_xp: -20, ..Summary::default() };
        assert_eq!(s.row(2, &mut Fake).text, b"[0xa5c6:300]");
        assert_eq!(s.row(3, &mut Fake).text, b"[0xa5c7:-20]");
        assert!(!Summary::default().row(2, &mut Fake).show);
    }

    /// Cases 4 and 5: the dark row shows for dark points and flashes while light is behind it
    /// (`field_0x4 < field_0x5`); cases 6: the net shift shows when both are non-zero and differ,
    /// takes the winning side's picture and flashes nothing.
    #[test]
    fn the_alignment_rows() {
        let s = Summary { light: 2, dark: 5, ..Summary::default() };
        let r = rows(&s);
        assert!(r[4].show && r[4].flash);
        assert!(r[5].show && !r[5].flash);
        assert!(r[6].show && !r[6].flash && r[6].has_text);
        assert_eq!((r[6].text.as_slice(), r[6].fill_from), (b"[0xbb3e]".as_slice(), Some(4)));
        let s = Summary { light: 6, dark: 1, ..Summary::default() };
        let r = rows(&s);
        assert!(!r[4].flash && r[5].flash);
        assert_eq!((r[6].text.as_slice(), r[6].fill_from), (b"[0xbb3f]".as_slice(), Some(5)));
        // Level, or one side alone: no net shift.
        for (l, d) in [(3, 3), (3, 0), (0, 3), (0, 0)] {
            assert!(!rows(&Summary { light: l, dark: d, ..Summary::default() })[6].show, "{l} {d}");
        }
        // The bytes compare unsigned.
        let s = Summary { light: 200, dark: 100, ..Summary::default() };
        assert!(s.row(5, &mut Fake).flash);
    }

    /// Case 7: each received line and a new line; a '<' or '{' sends the whole through ParseStr;
    /// the string 0xa5ca has the lot as CUSTOM0.
    #[test]
    fn the_received_row_joins_the_lines() {
        let s = Summary { received: vec![b"Medpac".to_vec(), b"<Name>'s gift".to_vec()], ..Summary::default() };
        let r = s.row(7, &mut Fake);
        assert!(r.show);
        assert_eq!(r.text, b"[0xa5ca:Medpac\n(Name)'s gift\n]");
        assert!(!Summary::default().row(7, &mut Fake).show);
        // An empty line is a line.
        let s = Summary { received: vec![Vec::new()], ..Summary::default() };
        assert_eq!(s.row(7, &mut Fake).text, b"[0xa5ca:\n]");
    }

    /// Cases 9 and 10: the names of the set bits (0 .. 11) joined by ", " in bit order; the string
    /// 0xbddf for the gains and 0xbde0 for the losses with the list as CUSTOM0.
    #[test]
    fn the_influence_rows_name_the_members() {
        let s = Summary { influence_gained: 1 | 1 << 3 | 1 << 11, influence_lost: 1 << 5, ..Summary::default() };
        assert_eq!(s.row(9, &mut Fake).text, b"[0xbddf:[0xbd07], [0xbd08], [0xbd09]]");
        assert_eq!(s.row(10, &mut Fake).text, b"[0xbde0:[0x6c76]]");
        // Bit 12 and above name nobody: nothing to show.
        let s = Summary { influence_gained: 1 << 12, ..Summary::default() };
        assert!(!s.row(9, &mut Fake).show);
    }

    /// Cases 0, 8, 11 and 12 only read their flag or number.
    #[test]
    fn the_plain_rows() {
        let s = Summary { flags: F_JOURNAL | F_LOST, fp_gained: 2, ..Summary::default() };
        let r = rows(&s);
        assert!(r[0].show && !r[0].has_text);
        assert!(r[8].show && r[11].show && !r[12].show);
        assert!(!Summary::default().row(0, &mut Fake).show);
    }

    /// : bits 0-10 of the flags, the numbers and the masks go; the hold count, the
    /// paused flag, the shifted flag and the list stay.
    #[test]
    fn clearing_keeps_the_hold_and_the_pause() {
        let mut s = Summary {
            flags: 0x7ff | 0x800,
            light: 1,
            dark: 2,
            undivided: 15,
            credits: 3,
            xp: 4,
            stealth_xp: 5,
            hold: 6,
            influence_gained: 7,
            influence_lost: 8,
            rep_gained: 1 << 0,
            rep_lost: 1 << 3,
            fp_gained: 9,
            fp_lost: 10,
            was_paused: true,
            shifted: true,
            received: vec![b"x".to_vec()],
            journal_notes: Vec::new(),
        };
        s.clear();
        assert_eq!(s.flags, 0x800);
        assert_eq!((s.light, s.dark, s.credits, s.xp, s.stealth_xp), (0, 0, 0, 0, 0));
        assert_eq!((s.influence_gained, s.influence_lost, s.rep_gained, s.rep_lost, s.fp_gained, s.fp_lost), (0, 0, 0, 0, 0, 0));
        assert_eq!((s.hold, s.was_paused, s.shifted, s.received.len()), (6, true, true, 1));
    }

    /// : the three sounds by flag (0xc, 0xd, 0xe, flags kept), the two effects (0x11
    /// and 0x12, flags cleared, the effect on the leader only when it has an area).
    #[test]
    fn the_sounds_and_the_alignment_effects() {
        let mut s = Summary { flags: F_SOUND_C | F_SOUND_E | F_LIGHT_FX | F_DARK_FX, ..Summary::default() };
        assert_eq!(
            s.flush_sounds(true),
            [Effect::GuiSound(0xc), Effect::GuiSound(0xe), Effect::GuiSound(0x11), Effect::Alignment { dark: true }, Effect::GuiSound(0x12), Effect::Alignment { dark: false }]
        );
        assert_eq!(s.flags, F_SOUND_C | F_SOUND_E);
        let mut t = Summary { flags: F_DARK_FX, ..Summary::default() };
        assert_eq!(t.flush_sounds(false), [Effect::GuiSound(0x11)]);
    }

    /// : the rows with something flash the HUD in order, the numbers cleared (row 6
    /// is left out).
    #[test]
    fn flushing_flashes_the_rows_with_something() {
        let mut s = Summary { flags: F_JOURNAL | F_RECEIVED, credits: 5, light: 4, dark: 1, influence_lost: 2, fp_lost: 1, ..Summary::default() };
        let e = s.flush(true);
        assert_eq!(e, [0u8, 1, 5, 7, 10, 12].map(Effect::HudFlash));
        assert_eq!(s.flags, 0);
        assert!(!s.pending());
    }

    /// virtual method: accept, back and the gamepad's two events on a press close the
    /// panel in the game's order; a release or another event does nothing.
    #[test]
    fn closing_runs_the_scripts_in_order() {
        let ctx = Ctx { leader_in_area: true, can_level_up: true, ..Ctx::default() };
        let mut s = Summary::default();
        s.flags = 0;
        let mut st = fake_screen();
        for e in CLOSING_EVENTS {
            let out = st.input(e, true, &ctx);
            assert_eq!(
                out,
                [
                    Effect::Destroy,
                    Effect::InputClass(0, 1),
                    Effect::Click,
                    Effect::RunScript("k_align_movie"),
                    Effect::SetGlobalBool("000_Level_Dlg_Fired"),
                    Effect::RunScript("k_level_dlg"),
                    Effect::SwitchOff,
                    Effect::PausedByCombat(false, 0)
                ]
            );
        }
        assert!(st.input(0x27, false, &ctx).is_empty());
        assert!(st.input(0x29, true, &ctx).is_empty());
        // Paused already: the pause is not given back; the dialog already fired: not again.
        st.data.was_paused = true;
        let out = st.input(0x28, true, &Ctx { level_dlg_fired: true, ..ctx });
        assert!(!out.contains(&Effect::PausedByCombat(false, 0)));
        assert!(!out.contains(&Effect::RunScript("k_level_dlg")));
        assert_eq!(s.flags, 0);
    }

    /// ShowStatusSummary: pending with the option: pause 6 and the panel; else the
    /// scripts and a flush.
    #[test]
    fn showing_needs_the_option_and_something_pending() {
        let mut st = fake_screen();
        st.data.add_event(event::XP, 10);
        let on = Ctx { option_on: true, paused: true, ..Ctx::default() };
        assert_eq!(st.show(&on), [Effect::PausedByCombat(true, 6), Effect::AddPanel, Effect::InputClass(2, 0)]);
        assert!(st.data.was_paused);
        let mut st = fake_screen();
        st.data.add_event(event::XP, 10);
        let out = st.show(&Ctx::default());
        assert_eq!(out, [Effect::RunScript("k_align_movie"), Effect::SwitchOff, Effect::HudFlash(2)]);
        assert!(!st.data.pending());
        // Option on but nothing pending: the same flush.
        let mut st = fake_screen();
        assert_eq!(st.show(&on), [Effect::RunScript("k_align_movie"), Effect::SwitchOff]);
    }

    /// The constructor's button height: `ftol(((scale - 1) * 0.1 + 1) * h)`: unchanged at scale 1,
    /// 5 % more at 1.5, 10 % at 2.
    #[test]
    fn the_ok_button_grows_a_little_with_the_scale() {
        assert_eq!(ok_height(1.0, 40), 40);
        assert_eq!(ok_height(1.5, 40), 42);
        assert_eq!(ok_height(2.0, 40), 44);
    }

    fn fake_screen() -> StatusSummary {
        StatusSummary {
            p: Panel { panel: 0, controls: Vec::new() },
            data: Summary::default(),
            rep_controls: Vec::new(),
            done: Vec::new(),
            open: true,
            rows: Vec::new(),
            log: Vec::new(),
        }
    }

    /// Over the install: the panel as the constructor builds it, the rows laid out for a summary
    /// (the OK button is under the last row, the panel holds them and is centred; the hidden
    /// rows are not visible; the texts are set).
    #[test]
    fn the_panel_lays_out_its_rows() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("world");
        let mut st = StatusSummary::new(&mut w).expect("summary");
        for tag in ["LBL_JOURNAL", "LBL_XP_DESC", "LBL_MAX_FP_LOST_DESC", "BTN_OK"] {
            assert!(st.p.get(tag).is_some(), "{tag}");
        }
        st.data.add_event(event::XP, 150);
        st.data.add_event(event::CREDITS, 200);
        st.data.add_event(event::LIGHT_SIDE, 3);
        let player = Player::default();
        let table = gui_dialog::token_table(&mut w.host);
        let out = st.settle(&mut HostTexts { host: &mut w.host, player: &player, table: &table });
        assert!(out[1].show && out[2].show && out[5].show);
        assert!(String::from_utf8_lossy(&out[2].text).contains("150"), "{:?}", String::from_utf8_lossy(&out[2].text));
        let effects = st.added(&mut w, out, &Ctx::default()).expect("added");
        let ok = st.p.get("BTN_OK").unwrap();
        let okx = gui_menu::extent_of(&mut w, ok + control::EXTENT).unwrap();
        let pe = gui_menu::extent_of(&mut w, st.p.panel + panel::EXTENT).unwrap();
        // The panel centred, the button inside it and centred, the effects end at the mouse.
        assert_eq!(pe[0], (1280 - pe[2]) / 2);
        assert_eq!(pe[1], (720 - pe[3]) / 2);
        assert_eq!(okx[0], (pe[2] - okx[2]) / 2);
        assert_eq!(okx[1] + okx[3] + 0x14, pe[3]);
        assert!(matches!(effects.last(), Some(Effect::MouseTo(..))));
        let visible = |w: &mut MemWorld<ResHost>, tag: &str| w.ri32(st.p.get(tag).unwrap() + control::FLAGS).unwrap() & control::VISIBLE as i32 != 0;
        assert!(visible(&mut w, "LBL_XP"));
        assert!(visible(&mut w, "LBL_CREDITS_DESC"));
        assert!(!visible(&mut w, "LBL_JOURNAL"));
        assert!(!visible(&mut w, "LBL_MAX_FP_LOST_DESC"));
        // The rows run down the panel: each shown row sits below the one before.
        let ys: Vec<i32> = ["LBL_CREDITS", "LBL_XP", "LBL_LIGHTSIDE"]
            .iter()
            .map(|t| gui_menu::extent_of(&mut w, st.p.get(t).unwrap() + control::EXTENT).unwrap()[1])
            .collect();
        assert!(ys[0] < ys[1] && ys[1] < ys[2], "{ys:?}");
        // The summary was cleared by the layout.
        assert_eq!(st.data.xp, 0);
    }

    /// Influence Gained for Atton (member 0) surfaces row 9 (`INFLUENCE_GAINED` + Atton's name strref)
    /// and opens the modal summary when `STATUS_SUMMARY` option is enabled.
    #[test]
    fn influence_gained_for_atton_builds_row_and_opens_modal() {
        let mut st = fake_screen();
        st.open = false;
        st.data.add_event(event::INFLUENCE_GAINED, 0);
        assert!(st.data.pending());
        let out = rows(&st.data);
        assert!(out[9].show);
        assert!(out[9].has_text);
        assert_eq!(String::from_utf8_lossy(&out[9].text), "[0xbddf:[0xbd07]]");
        assert!(!out[10].show);
        let on = Ctx { option_on: true, paused: false, leader_in_area: true, ..Ctx::default() };
        assert_eq!(st.show(&on), [Effect::PausedByCombat(true, 6), Effect::AddPanel, Effect::InputClass(2, 0)]);
        assert!(!st.data.was_paused);
        st.open = true;
        let closed = st.input(0x27, true, &on);
        assert!(!st.open);
        assert!(closed.contains(&Effect::Destroy));
        assert!(closed.contains(&Effect::PausedByCombat(false, 0)));
    }

    #[test]
    fn undivided_points_shows_purple_icon_and_text_without_shifting_light_or_dark() {
        let mut s = Summary::default();
        s.add_event(event::UNDIVIDED, 15);
        assert!(s.pending());
        assert_eq!((s.light, s.dark, s.undivided), (0, 0, 15));
        let r = rows(&s);
        assert!(!r[4].show && !r[5].show, "no light/dark rows shown for pure Undivided gain");
        assert!(r[6].show && r[6].has_text);
        assert_eq!(r[6].text, b"Undivided Points Gained");
        assert_eq!(r[6].fill_texture, Some(ICON_ALIGN_PURPLE));
        let fx = s.flush_sounds(true);
        assert_eq!(fx, vec![Effect::GuiSound(0x12)]);
        s.clear();
        assert_eq!((s.undivided, s.flags), (0, 0));
    }

    #[test]
    fn three_unique_alignment_icons_wire_rows_4_5_6_with_pure_white_tint() {
        // ResRef length & lowercase ASCII contract (<= 16 bytes for Odyssey CResRef).
        for icon in [ICON_ALIGN_LIGHT, ICON_ALIGN_DARK, ICON_ALIGN_PURPLE] {
            assert!(icon.len() <= 16 && icon.is_ascii() && icon == icon.to_ascii_lowercase(), "bad resref: {icon}");
        }
        assert_eq!(ALIGN_ICON_TINT_WHITE, [1.0, 1.0, 1.0]);

        // Pure Dark gain -> Row 4 uses pr_align_dark
        let s_dark = Summary { dark: 8, ..Summary::default() };
        let r_dark = rows(&s_dark);
        assert!(r_dark[4].show);
        assert_eq!(r_dark[4].fill_texture, Some("pr_align_dark"));
        assert!(!r_dark[5].show && !r_dark[6].show);

        // Pure Light gain -> Row 5 uses pr_align_light
        let s_light = Summary { light: 6, ..Summary::default() };
        let r_light = rows(&s_light);
        assert!(r_light[5].show);
        assert_eq!(r_light[5].fill_texture, Some("pr_align_light"));
        assert!(!r_light[4].show && !r_light[6].show);

        // Mixed Net Dark -> Row 4 & Row 6 use pr_align_dark; Row 5 uses pr_align_light
        let s_net_dark = Summary { light: 2, dark: 9, ..Summary::default() };
        let r_nd = rows(&s_net_dark);
        assert_eq!(r_nd[4].fill_texture, Some("pr_align_dark"));
        assert_eq!(r_nd[5].fill_texture, Some("pr_align_light"));
        assert_eq!(r_nd[6].fill_texture, Some("pr_align_dark"));
        assert_eq!(r_nd[6].fill_from, Some(4));

        // Mixed Net Light -> Row 5 & Row 6 use pr_align_light; Row 4 uses pr_align_dark
        let s_net_light = Summary { light: 10, dark: 3, ..Summary::default() };
        let r_nl = rows(&s_net_light);
        assert_eq!(r_nl[4].fill_texture, Some("pr_align_dark"));
        assert_eq!(r_nl[5].fill_texture, Some("pr_align_light"));
        assert_eq!(r_nl[6].fill_texture, Some("pr_align_light"));
        assert_eq!(r_nl[6].fill_from, Some(5));

        // Undivided takes precedence on Row 6 with pr_align_purple
        let s_undiv = Summary { undivided: 2, ..Summary::default() };
        let r_u = rows(&s_undiv);
        assert_eq!(r_u[6].fill_texture, Some("pr_align_purple"));
    }

    #[test]
    fn alignment_icons_apply_pure_white_border_tint_on_live_panel() {
        let Some(game) = tsl_render::steam_install() else { return };
        if !tsl_render::resources::has_redemption_runtime_texture(ICON_ALIGN_LIGHT)
            || !tsl_render::resources::has_redemption_runtime_texture(ICON_ALIGN_DARK)
            || !tsl_render::resources::has_redemption_runtime_texture(ICON_ALIGN_PURPLE)
        {
            return;
        }
        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("world");
        let mut st = StatusSummary::new(&mut w).expect("summary");
        st.data.add_event(event::DARK_SIDE, (-5i8) as u8 as u32);
        st.data.add_event(event::LIGHT_SIDE, 3);
        st.data.add_event(event::UNDIVIDED, 2);
        let player = Player::default();
        let table = gui_dialog::token_table(&mut w.host);
        let settled = st.settle(&mut HostTexts { host: &mut w.host, player: &player, table: &table });
        let _ = st.added(&mut w, settled, &Ctx::default()).expect("added");

        for (tag, expected_resref) in [
            ("LBL_DARKSIDE", ICON_ALIGN_DARK),
            ("LBL_LIGHTSIDE", ICON_ALIGN_LIGHT),
            ("LBL_NETSHIFT", ICON_ALIGN_PURPLE),
        ] {
            let lbl = st.p.get(tag).expect(tag);
            let fill_addr = lbl + label::BORDER + tsl_gui::obj::border::PARAMS + tsl_gui::obj::border::P_FILL;
            let mut raw = [0u8; 16];
            for (k, slot) in raw.iter_mut().enumerate() {
                *slot = w.r8(fill_addr + k as u32).expect("fill byte");
            }
            let name = String::from_utf8_lossy(&raw[..raw.iter().position(|&b| b == 0).unwrap_or(16)]).to_string();
            assert_eq!(name, expected_resref, "{tag} fill texture");
            let col_addr = lbl + label::BORDER + tsl_gui::obj::border::COLOR;
            let rgb = [
                f32::from_bits(w.r32(col_addr).unwrap()),
                f32::from_bits(w.r32(col_addr + 4).unwrap()),
                f32::from_bits(w.r32(col_addr + 8).unwrap()),
            ];
            assert_eq!(rgb, ALIGN_ICON_TINT_WHITE, "{tag} must keep pure-white [1,1,1] tint");
        }
    }

    #[test]
    fn reputation_flag_events_cover_all_12_factions_stack_and_chime_cleanly() {
        // ResRef & event ID invariants (zero collision with vanilla 0..12 or sounds 100..102).
        assert_eq!(event::REP_GAINED, 13);
        assert_eq!(event::REP_LOST, 14);
        assert_eq!(text::FACTIONS.len(), tsl_sim::faction_bridge::FactionId::COUNT);
        for icon in [ICON_REP_FLAG_POS, ICON_REP_FLAG_NEG] {
            assert!(icon.len() <= 16 && icon.is_ascii() && icon == icon.to_ascii_lowercase());
        }

        // Every canonical faction index 0..=11 maps cleanly; out-of-range indices (>= 12) are ignored.
        let mut s = Summary::default();
        s.add_event(event::REP_GAINED, 12);
        s.add_event(event::REP_LOST, 99);
        assert!(!s.pending());
        assert_eq!((s.rep_gained, s.rep_lost), (0, 0));

        // Multi-faction shift in one conversation: TSF + Ithorians gained, Exchange + Czerka lost.
        s.add_event(event::REP_GAINED, 0);
        s.add_event(event::REP_GAINED, 2);
        s.add_event(event::REP_LOST, 1);
        s.add_event(event::REP_LOST, 3);
        assert!(s.pending());
        assert_eq!(s.rep_gained, (1 << 0) | (1 << 2));
        assert_eq!(s.rep_lost, (1 << 1) | (1 << 3));

        // Aggregate rows 13 & 14 work cleanly too.
        let r13 = s.row(13, &mut Fake);
        let r14 = s.row(14, &mut Fake);
        assert!(r13.show && r13.has_text && !r13.flash);
        assert_eq!(r13.fill_texture, Some(ICON_REP_FLAG_POS));
        assert_eq!(
            String::from_utf8_lossy(&r13.text),
            "Telos Security Force: Rep Gained\nIthorian Restoration Project: Rep Gained"
        );
        assert!(r14.show && r14.has_text && !r14.flash);
        assert_eq!(r14.fill_texture, Some(ICON_REP_FLAG_NEG));
        assert_eq!(
            String::from_utf8_lossy(&r14.text),
            "The Exchange: Rep Lost\nCzerka Corporation: Rep Lost"
        );

        // Per-faction stacked rows give every faction its own dedicated White/Black Flag row.
        let stacked = s.reputation_rows();
        assert_eq!(stacked.len(), 4);
        assert_eq!(String::from_utf8_lossy(&stacked[0].text), "Telos Security Force: Rep Gained");
        assert_eq!(stacked[0].fill_texture, Some(ICON_REP_FLAG_POS));
        assert_eq!(String::from_utf8_lossy(&stacked[1].text), "Ithorian Restoration Project: Rep Gained");
        assert_eq!(stacked[1].fill_texture, Some(ICON_REP_FLAG_POS));
        assert_eq!(String::from_utf8_lossy(&stacked[2].text), "The Exchange: Rep Lost");
        assert_eq!(stacked[2].fill_texture, Some(ICON_REP_FLAG_NEG));
        assert_eq!(String::from_utf8_lossy(&stacked[3].text), "Czerka Corporation: Rep Lost");
        assert_eq!(stacked[3].fill_texture, Some(ICON_REP_FLAG_NEG));

        // Clean chimes emitted without bogus HudFlash >= 13, then flags cleared cleanly.
        let fx = s.flush(true);
        assert_eq!(fx, vec![Effect::GuiSound(0xd), Effect::GuiSound(0xe)]);
        assert!(!s.pending());
        assert_eq!((s.rep_gained, s.rep_lost), (0, 0));

        // Verify all 12 canonical factions format cleanly as pure ASCII.
        for bit in 0..12u32 {
            let mut single = Summary::default();
            single.add_event(event::REP_GAINED, bit);
            single.add_event(event::REP_LOST, bit);
            let rows = single.reputation_rows();
            assert_eq!(rows.len(), 2);
            let g = String::from_utf8_lossy(&rows[0].text);
            let l = String::from_utf8_lossy(&rows[1].text);
            assert!(g.ends_with(": Rep Gained") && g.is_ascii(), "{g}");
            assert!(l.ends_with(": Rep Lost") && l.is_ascii(), "{l}");
        }
    }

    #[test]
    fn reputation_flag_rows_stack_and_render_with_white_tint_on_live_panel() {
        let Some(game) = tsl_render::steam_install() else { return };
        assert!(tsl_render::resources::has_redemption_runtime_texture(ICON_REP_FLAG_POS));
        assert!(tsl_render::resources::has_redemption_runtime_texture(ICON_REP_FLAG_NEG));

        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("world");
        let mut st = StatusSummary::new(&mut w).expect("summary");
        let player = Player::default();
        let table = gui_dialog::token_table(&mut w.host);

        // Popup 1: Companion Influence + 2 White Flag gains + 2 Black Flag losses stacked together.
        st.data.add_event(event::INFLUENCE_GAINED, 0);
        st.data.add_event(event::REP_GAINED, 0); // TSF
        st.data.add_event(event::REP_GAINED, 2); // Ithorians
        st.data.add_event(event::REP_LOST, 1); // Exchange
        st.data.add_event(event::REP_LOST, 3); // Czerka
        let settled = st.settle(&mut HostTexts { host: &mut w.host, player: &player, table: &table });
        assert_eq!(settled.len(), 13 + 4);
        let fx = st.added(&mut w, settled, &Ctx::default()).expect("added popup 1");
        assert!(fx.contains(&Effect::GuiSound(0xd)));
        assert!(fx.contains(&Effect::GuiSound(0xe)));

        let visible = |w: &mut MemWorld<ResHost>, st: &StatusSummary, tag: &str| {
            w.ri32(st.p.get(tag).unwrap() + control::FLAGS).unwrap() & control::VISIBLE as i32 != 0
        };
        assert!(visible(&mut w, &st, "LBL_INFLUENCE_RECV"));

        let mut prev_y = gui_menu::extent_of(&mut w, st.p.get("LBL_INFLUENCE_RECV").unwrap() + control::EXTENT).unwrap()[1];
        let expected = [
            ("LBL_REP_0", "LBL_REP_0_DESC", ICON_REP_FLAG_POS, "Telos Security Force: Rep Gained"),
            ("LBL_REP_1", "LBL_REP_1_DESC", ICON_REP_FLAG_POS, "Ithorian Restoration Project: Rep Gained"),
            ("LBL_REP_2", "LBL_REP_2_DESC", ICON_REP_FLAG_NEG, "The Exchange: Rep Lost"),
            ("LBL_REP_3", "LBL_REP_3_DESC", ICON_REP_FLAG_NEG, "Czerka Corporation: Rep Lost"),
        ];
        for (lbl_tag, desc_tag, exp_icon, exp_text) in expected {
            assert!(visible(&mut w, &st, lbl_tag), "{lbl_tag} visible");
            assert!(visible(&mut w, &st, desc_tag), "{desc_tag} visible");
            let lbl = st.p.get(lbl_tag).expect(lbl_tag);
            let desc = st.p.get(desc_tag).expect(desc_tag);
            let y = gui_menu::extent_of(&mut w, lbl + control::EXTENT).unwrap()[1];
            assert!(y > prev_y, "{lbl_tag} y={y} must stack strictly below prev_y={prev_y}");
            prev_y = y;

            let fill_addr = lbl + label::BORDER + tsl_gui::obj::border::PARAMS + tsl_gui::obj::border::P_FILL;
            let mut raw = [0u8; 16];
            for (k, slot) in raw.iter_mut().enumerate() {
                *slot = w.r8(fill_addr + k as u32).expect("fill byte");
            }
            let icon_name = String::from_utf8_lossy(&raw[..raw.iter().position(|&b| b == 0).unwrap_or(16)]).to_string();
            assert_eq!(icon_name, exp_icon, "{lbl_tag} icon texture");

            let col_addr = lbl + label::BORDER + tsl_gui::obj::border::COLOR;
            let rgb = [
                f32::from_bits(w.r32(col_addr).unwrap()),
                f32::from_bits(w.r32(col_addr + 4).unwrap()),
                f32::from_bits(w.r32(col_addr + 8).unwrap()),
            ];
            assert_eq!(rgb, ALIGN_ICON_TINT_WHITE, "{lbl_tag} must keep pure-white [1,1,1] tint");

            let got_text = gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, desc);
            assert_eq!(got_text, exp_text, "{desc_tag} text");
        }

        // Popup 2: Reuse the same StatusSummary panel with only 1 Black Flag loss; pooled rows 1..3 MUST hide!
        st.data.add_event(event::REP_LOST, 11); // G0-T0's Shadow Network
        let settled2 = st.settle(&mut HostTexts { host: &mut w.host, player: &player, table: &table });
        assert_eq!(settled2.len(), 13 + 1);
        let _ = st.added(&mut w, settled2, &Ctx::default()).expect("added popup 2");
        assert!(visible(&mut w, &st, "LBL_REP_0"));
        assert!(!visible(&mut w, &st, "LBL_REP_1"), "unused pooled rep row 1 must hide");
        assert!(!visible(&mut w, &st, "LBL_REP_2"), "unused pooled rep row 2 must hide");
        assert!(!visible(&mut w, &st, "LBL_REP_3"), "unused pooled rep row 3 must hide");
        let got_text2 = gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, st.p.get("LBL_REP_0_DESC").unwrap());
        assert_eq!(got_text2, "G0-T0's Shadow Network: Rep Lost");
    }
}
