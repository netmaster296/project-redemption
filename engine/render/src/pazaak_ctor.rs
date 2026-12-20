//! Left out of the game's steps: the exception frame and the destructors of the tag strings and the local CResRefs (their
//! memory is the world's scratch).

use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};

use crate::pazaak_display::at;

/// The object's size.
pub const SIZE: u32 = at::SIZE;

pub const VTABLE: u32 = 0x009a_6404;
pub const CARD_VTABLE: u32 = 0x009a_5da4;
pub const ACTIVATED_VTABLE: u32 = 0x009a_5cfc;

pub static VTABLES: &[(u32, &[u32])] = &[
    (VTABLE, &[
        0x0088c0e0, 0x0040e980, 0x0040ec00, 0x0040e770, 0x00681880, 0x00623320, 0x00623320, 0x00623320, 0x00623320, 0x00623320,
        0x00458940, 0x004558a0, 0x004558a0, 0x0088e510, 0x0040e770, 0x0088d5d0, 0x0040eae0, 0x0040e7b0, 0x0088c650, 0x0040f4c0,
        0x0040e7d0, 0x0040e7e0, 0x008878d0, 0x0040e800, 0x0040e820, 0x0040e840, 0x0040fc50, 0x0040ffb0,
    ]),
    (CARD_VTABLE, &[
        0x00885eb0, 0x00419ed0, 0x0042a470, 0x00418750, 0x00886820, 0x00623320, 0x008867d0, 0x008868d0, 0x00623320, 0x004192a0,
        0x004558a0, 0x004558a0, 0x00458940, 0x00414ba0, 0x008865a0, 0x00886790, 0x0041a290, 0x00418d20, 0x00885fa0, 0x00458940,
        0x004558a0, 0x004558a0, 0x00458940, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0,
        0x004558a0, 0x00418fe0, 0x00885e90, 0x00419240, 0x0041a210, 0x0041a270, 0x00419420, 0x00886600, 0x00419e90, 0x00419dc0,
    ]),
    (ACTIVATED_VTABLE, &[
        0x00885ab0, 0x00419ed0, 0x0042a470, 0x00418750, 0x00681880, 0x00623320, 0x00419130, 0x00419190, 0x00623320, 0x004192a0,
        0x004558a0, 0x004558a0, 0x00458940, 0x00414ba0, 0x00885b20, 0x0041a110, 0x0041a290, 0x00418d20, 0x00419f80, 0x00458940,
        0x004558a0, 0x004558a0, 0x00458940, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0,
        0x004558a0, 0x00418fe0, 0x004190a0, 0x00419240, 0x00885ca0, 0x0041a270, 0x00419420, 0x0042a470, 0x00419e90, 0x00419dc0,
    ]),
];

// --- The functions it calls ------------------------------------------------------------------------

const F_PANEL_CTOR: u32 = 0x0040_e5a0;
const F_START_LOAD: u32 = 0x0040_ee40;
const F_STOP_LOAD: u32 = 0x0040_f5a0;
const F_LOAD_CONTROL: u32 = 0x0040_f620;
const F_SET_FILL: u32 = 0x0041_4840;
const F_SET_ALIGNMENT: u32 = 0x0041_6fa0;
const F_SET_TEXT: u32 = 0x0041_6e30;
const F_ADD_EVENT: u32 = 0x0041_8af0;
const F_LABEL_CTOR: u32 = 0x0041_9740;
const F_BUTTON_CTOR: u32 = 0x0041_a510;
/// CSWGuiMessageBox::CSWGuiMessageBox, CSWGuiTutorial::CSWGuiTutorial, CSWGuiMessageBox::SetAllowCancel.
pub const F_MESSAGE_BOX_CTOR: u32 = 0x0075_ae40;
pub const F_TUTORIAL_CTOR: u32 = 0x0088_6950;
pub const F_SET_ALLOW_CANCEL: u32 = 0x0075_bb00;
pub const F_GLYPH: u32 = 0x0076_0ea0;
/// CServerExoApp::GetCreatureByGameObjectID, CSWSCreatureStats::GetFullName, CSWTlkTable::GetObjectGender,
/// CTlkTable::ParseStr.
const F_GET_CREATURE: u32 = 0x0051_c100;
const F_GET_FULL_NAME: u32 = 0x006a_4c30;
const F_OBJECT_GENDER: u32 = 0x007f_eec0;
const F_PARSE_STR: u32 = 0x0071_ebd0;
/// g_pAppManager and the talk table.
const APP_MANAGER: u32 = 0x00a1_b4a4;
const TLK: u32 = 0x00a1_b4b4;

/// The handlers the constructor registers (CSWGuiControl::AddEvent: the event, the screen, the member function).
pub mod handler {
    /// A hand card: clicked (0x27), dropped (0x17feb), 0x1f9, the sign key (0x44).
    pub const HAND_CLICK: u32 = 0x0088_ee30;
    pub const HAND_DROP: u32 = 0x0088_f690;
    pub const HAND_1F9: u32 = 0x0088_f770;
    pub const HAND_SIGN: u32 = 0x0088_f7b0;
    /// BTN_FLIPn and BTN_CHANGEn.
    pub const FLIP: u32 = 0x0088_f7f0;
    pub const CHANGE: u32 = 0x0088_f840;
    /// End Turn, Stand, the two zones, Forfeit.
    pub const END_TURN: u32 = 0x0088_f070;
    pub const STAND: u32 = 0x0088_f180;
    pub const PLAY_ZONE: u32 = 0x0088_eff0;
    pub const FLIP_ZONE: u32 = 0x0088_f030;
    pub const FORFEIT: u32 = 0x0088_f890;
    /// The tutorial window's callback (SetCallback on the screen's CSWGuiTutorial).
    pub const TUTORIAL: u32 = 0x0088_eaa0;
    pub const ALL: [u32; 11] = [HAND_CLICK, HAND_DROP, HAND_1F9, HAND_SIGN, FLIP, CHANGE, END_TURN, STAND, PLAY_ZONE, FLIP_ZONE, FORFEIT];
}

/// The events a hand card answers (the constructor's AddEvent on BTN_PLRSIDEn).
pub const EV_CLICK: u32 = 0x27;
pub const EV_DROP: u32 = 0x17feb;
pub const EV_1F9: u32 = 0x1f9;
pub const EV_SIGN: u32 = 0x44;

// --- The members' offsets the constructor names that `at` does not -------------------------------------

pub const PLR_NAME: u32 = 0x68;
pub const NPC_NAME: u32 = 0x1b0;
pub const PLR_TOTAL: u32 = 0x2f8;
pub const NPC_TOTAL: u32 = 0x440;
pub const PLR_SIDEDECK: u32 = 0x588;
pub const NPC_SIDEDECK: u32 = 0x6d0;
pub const PLR_TURN: u32 = 0x818;
pub const NPC_TURN: u32 = 0x960;
pub const PLR_SCORE: u32 = 0xaa8;
pub const NPC_SCORE: u32 = 0xe80;
pub const LABEL: u32 = 0x148;
pub const FORFEIT: u32 = 0x7420;
pub const MESSAGE_BOX: u32 = 0x8290;
/// The tutorial's enabled word, the four sound names, the screen's.
pub const TUTORIAL_ENABLED: u32 = 0x9630;
pub const SOUNDS: u32 = 0x9638;
pub const UNKNOWN_9648: u32 = 0x9648;
/// A card's face label, inside the card.
pub const CARD_LABEL: u32 = 0x1d0;
const ID: u32 = 0x54;
const FLAGS: u32 = 0x48;
const HIGHLIGHTS: u32 = 4;
const MOUSE_TRANSPARENT: u32 = 0x20;

/// The four sound names' strings in the game's.rdata ("mgs_startturn", "mgs_drawmain", "mgs_playside", "mgs_warnbust").
pub const SOUND_NAMES: [u32; 4] = [0x009a_63f0, 0x009a_63e0, 0x009a_63d0, 0x009a_63c0];

/// A call the constructor makes into code that is not the pazaak screens'.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outside {
    /// CSWGuiMessageBox::CSWGuiMessageBox(manager).
    MessageBox { manager: u32 },
    /// CSWGuiTutorial::CSWGuiTutorial(manager).
    Tutorial { manager: u32 },
    /// CSWGuiMessageBox::SetAllowCancel(0) on.
    AllowCancel,
    /// The opponent's name on LBL_NPCNAME: GetCreatureByGameObjectID(id) on the server app and, for a creature, its
    /// GetFullName through ParseStr into the label's text.
    OpponentName { id: u32 },
    /// : the B button's glyph before BTN_FORFEITGAME's text.
    Glyph { control: u32 },
}

/// The [`Outside`] calls as the engine makes them (its functions at their addresses, the opponent's name with the
/// constructor's own steps).
pub fn by_address(w: &mut dyn World, s: u32, call: Outside) -> Res<()> {
    match call {
        Outside::MessageBox { manager } => {
            w.tcall(F_MESSAGE_BOX_CTOR, s + MESSAGE_BOX, &[manager])?;
        }
        Outside::Tutorial { manager } => {
            w.tcall(F_TUTORIAL_CTOR, s + at::TUTORIAL, &[manager])?;
        }
        Outside::AllowCancel => {
            w.tcall(F_SET_ALLOW_CANCEL, s + MESSAGE_BOX, &[0])?;
        }
        Outside::OpponentName { id } => {
            let apps = w.r32(APP_MANAGER)?;
            let server = w.r32(apps + 8)?;
            let creature = w.tcall(F_GET_CREATURE, server, &[id])?;
            if creature != 0 {
                let name = w.scratch(8)?;
                let stats = w.r32(creature + 0x1198)?;
                w.tcall(F_GET_FULL_NAME, stats, &[name])?;
                let tlk = w.r32(TLK)?;
                w.w32(tlk + 0x58, creature)?;
                let gender = w.tcall(F_OBJECT_GENDER, tlk, &[])?;
                w.w8(tlk + 0x3c, gender as u8)?;
                w.wbits(tlk + 0x5c, 1, 1)?;
                w.tcall(F_PARSE_STR, tlk, &[name])?;
                w.tcall(F_SET_TEXT, s + NPC_NAME + 0xf0, &[name])?;
                w.exo_drop(name)?;
            }
        }
        Outside::Glyph { control } => {
            w.ccall(F_GLYPH, &[control, 0x62])?;
        }
    }
    Ok(())
}

/// One LoadControl the constructor made: the tag, the member's offset in the screen, the class built there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Load {
    pub tag: String,
    pub offset: u32,
    pub class: Class,
}

/// What [`construct`] built, for the callers that find controls by tag.
#[derive(Clone, Debug, Default)]
pub struct Built {
    pub loads: Vec<Load>,
}

impl Built {
    /// The controls by tag, at their addresses in the screen `s`.
    pub fn controls(&self, s: u32) -> Vec<(String, Class, u32)> {
        self.loads.iter().map(|l| (l.tag.clone(), l.class, s + l.offset)).collect()
    }
}

pub fn card_ctor(w: &mut dyn World, c: u32) -> Res<()> {
    w.tcall(F_BUTTON_CTOR, c, &[])?;
    w.w32(c, CARD_VTABLE)?;
    w.tcall(F_LABEL_CTOR, c + CARD_LABEL, &[])?;
    w.w32(c + at::FACE + 4, 0)?;
    w.w32(c + at::FACE + 8, 0)?;
    w.w32(c + at::DRAGGABLE, 1)?;
    w.w32(c + at::SELECTABLE, 1)?;
    w.w32(c + at::FACE, u32::MAX)?;
    w.w32(c + at::FACE + 4, 0)?;
    w.w32(c + at::FACE + 8, 0)?;
    w.wbits(c + CARD_LABEL + FLAGS, MOUSE_TRANSPARENT, MOUSE_TRANSPARENT)
}

pub fn activated_ctor(w: &mut dyn World, b: u32) -> Res<()> {
    w.tcall(F_BUTTON_CTOR, b, &[])?;
    w.w32(b, ACTIVATED_VTABLE)?;
    for i in 0..3 {
        w.wf32(b + 0x1d4 + 4 * i, 0.0)?;
    }
    w.wf32(b + 0x1d0, -1.0)?;
    let f = w.r32(b + FLAGS)?;
    w.w32(b + FLAGS, f | 8)
}

struct Ctor<'a> {
    w: &'a mut dyn World,
    s: u32,
    built: Built,
}

impl Ctor<'_> {
    /// (member, CExoString(tag), 1, 1) on the screen.
    fn load(&mut self, off: u32, tag: &str, class: Class) -> Res<()> {
        let t = self.w.scratch(8)?;
        self.w.exo_init(t, tag.as_bytes())?;
        self.w.tcall(F_LOAD_CONTROL, self.s, &[self.s + off, t, 1, 1])?;
        self.w.exo_drop(t)?;
        self.built.loads.push(Load { tag: tag.to_string(), offset: off, class });
        Ok(())
    }

    fn label(&mut self, off: u32) -> Res<()> {
        self.w.tcall(F_LABEL_CTOR, self.s + off, &[])?;
        Ok(())
    }

    fn button(&mut self, off: u32) -> Res<()> {
        self.w.tcall(F_BUTTON_CTOR, self.s + off, &[])?;
        Ok(())
    }

    fn add_event(&mut self, off: u32, event: u32, handler: u32) -> Res<()> {
        self.w.tcall(F_ADD_EVENT, self.s + off, &[event, self.s, handler])?;
        Ok(())
    }

    /// `(flags &!mask) | value` on the member's.
    fn flags(&mut self, off: u32, mask: u32, value: u32) -> Res<()> {
        self.w.wbits(self.s + off + FLAGS, mask, value)
    }

    fn w32(&mut self, off: u32, v: u32) -> Res<()> {
        self.w.w32(self.s + off, v)
    }
}

/// The constructor on the block at `s` (0x9668 bytes from the game's operator new): `manager` the GUI manager, `game` the
/// CSWPazaak, `show_tutorial` PlayPazaak's argument, `opponent` its object id. `outside` makes the [`Outside`] calls.
pub fn construct(w: &mut dyn World, s: u32, manager: u32, game: u32, show_tutorial: u32, opponent: u32, outside: &mut dyn FnMut(&mut dyn World, Outside) -> Res<()>) -> Res<Built> {
    let mut c = Ctor { w, s, built: Built::default() };
    c.w.tcall(F_PANEL_CTOR, s, &[manager])?;
    c.w32(0, VTABLE)?;
    for off in [PLR_NAME, NPC_NAME, PLR_TOTAL, NPC_TOTAL, PLR_SIDEDECK, NPC_SIDEDECK, PLR_TURN, NPC_TURN] {
        c.label(off)?;
    }
    for base in [PLR_SCORE, NPC_SCORE] {
        for i in 0..3 {
            c.label(base + i * LABEL)?;
        }
    }
    for (base, n) in [(at::PLR_BOARD, 9), (at::HAND, 4), (at::NPC_BOARD, 9), (at::NPC_HAND, 4)] {
        for i in 0..n {
            card_ctor(c.w, s + base + i * at::CARD)?;
        }
    }
    for base in [at::FLIP, at::CHANGE] {
        for i in 0..4 {
            c.button(base + i * at::BUTTON)?;
        }
    }
    c.button(FORFEIT)?;
    for off in [at::FLIP_ICON, at::FLIP_LEGEND, at::CHANGE_ICON, at::CHANGE_LEGEND] {
        c.label(off)?;
    }
    for off in [at::END_TURN, at::STAND, at::PLAY_ZONE, at::FLIP_ZONE] {
        activated_ctor(c.w, s + off)?;
    }
    outside(c.w, Outside::MessageBox { manager })?;
    outside(c.w, Outside::Tutorial { manager })?;
    for (i, name) in SOUND_NAMES.iter().enumerate() {
        c.w32(SOUNDS + 4 * i as u32, *name)?;
    }
    c.w32(at::GAME, game)?;
    c.w32(at::STATE, 0)?;
    c.w.wf32(s + at::TIMER, -1.0)?;
    c.w32(at::BITS, 0)?;
    c.w32(at::SELECTED, u32::MAX)?;
    c.w32(UNKNOWN_9648, 0)?;
    c.w32(at::MODE, 0)?;
    c.w32(at::TUTORIAL + 0x70, s)?;
    c.w32(at::TUTORIAL + 0x6c, handler::TUTORIAL)?;
    c.w32(at::TUTORIAL + 0x74, 0)?;
    // : PlayPazaak's showTutorial in the tutorial's enabled word, after its constructor set it to 1.
    c.w32(TUTORIAL_ENABLED, show_tutorial)?;
    outside(c.w, Outside::AllowCancel)?;
    let r = c.w.scratch(16)?;
    c.w.write(r, &tsl_gui::funcs::draw::resref_of(b"pazaakgame_p"))?;
    c.w.tcall(F_START_LOAD, s, &[r, 1, 1])?;
    for (off, tag) in [(PLR_NAME, "LBL_PLRNAME"), (NPC_NAME, "LBL_NPCNAME"), (PLR_TOTAL, "LBL_PLRTOTAL"), (NPC_TOTAL, "LBL_NPCTOTAL"), (PLR_SIDEDECK, "LBL_PLRSIDEDECK"), (NPC_SIDEDECK, "LBL_NPCSIDEDECK"), (PLR_TURN, "LBL_PLRTURN"), (NPC_TURN, "LBL_NPCTURN")] {
        c.load(off, tag, Class::Label)?;
    }
    // The two turn lights off: SetFillImage(CResRef("PZ_PLAYERLITEOFF"), 0) on each label's border parameters.
    for off in [PLR_TURN, NPC_TURN] {
        let r = c.w.scratch(16)?;
        c.w.write(r, &tsl_gui::funcs::draw::resref_of(b"PZ_PLAYERLITEOFF"))?;
        c.w.tcall(F_SET_FILL, s + off + 0x74, &[r, 0])?;
    }
    for i in 0..3 {
        c.load(PLR_SCORE + i * LABEL, &format!("LBL_PLRSCORE{i}"), Class::Label)?;
    }
    for i in 0..3 {
        c.load(NPC_SCORE + i * LABEL, &format!("LBL_NPCSCORE{i}"), Class::Label)?;
    }
    for (off, tag) in [(at::FLIP_ICON, "LBL_FLIPICON"), (at::FLIP_LEGEND, "LBL_FLIPLEGEND"), (at::CHANGE_ICON, "LBL_CHANGEICON"), (at::CHANGE_LEGEND, "LBL_CHANGELEGEND")] {
        c.load(off, tag, Class::Label)?;
    }
    c.load(FORFEIT, "BTN_FORFEITGAME", Class::Button)?;
    for i in 0..9u32 {
        let (plr, npc) = (at::PLR_BOARD + i * at::CARD, at::NPC_BOARD + i * at::CARD);
        c.load(plr, &format!("BTN_PLR{i}"), Class::Button)?;
        c.load(plr + CARD_LABEL, &format!("LBL_PLR{i}"), Class::Label)?;
        c.load(npc, &format!("BTN_NPC{i}"), Class::Button)?;
        c.load(npc + CARD_LABEL, &format!("LBL_NPC{i}"), Class::Label)?;
        // The opponent's board card mouse-transparent; the player's disabled (dispatch table, SetEnabled(0)) and not
        // draggable.
        c.flags(npc, MOUSE_TRANSPARENT, MOUSE_TRANSPARENT)?;
        c.w.vcall(s + plr, 0x88, &[0])?;
        c.w32(plr + at::DRAGGABLE, 0)?;
    }
    for i in 0..4u32 {
        let (hand, npc) = (at::HAND + i * at::CARD, at::NPC_HAND + i * at::CARD);
        let (flip, change) = (at::FLIP + i * at::BUTTON, at::CHANGE + i * at::BUTTON);
        c.load(hand, &format!("BTN_PLRSIDE{i}"), Class::Button)?;
        c.load(hand + CARD_LABEL, &format!("LBL_PLRSIDE{i}"), Class::Label)?;
        c.load(flip, &format!("BTN_FLIP{i}"), Class::Button)?;
        c.load(change, &format!("BTN_CHANGE{i}"), Class::Button)?;
        c.w32(hand + ID, i)?;
        c.w32(flip + ID, i)?;
        c.w32(change + ID, i)?;
        c.load(npc, &format!("BTN_NPCSIDE{i}"), Class::Button)?;
        c.load(npc + CARD_LABEL, &format!("LBL_NPCSIDE{i}"), Class::Label)?;
        c.add_event(hand, EV_CLICK, handler::HAND_CLICK)?;
        c.add_event(hand, EV_DROP, handler::HAND_DROP)?;
        c.add_event(hand, EV_1F9, handler::HAND_1F9)?;
        c.add_event(hand, EV_SIGN, handler::HAND_SIGN)?;
        c.flags(hand, HIGHLIGHTS, 0)?;
        c.flags(npc, MOUSE_TRANSPARENT, MOUSE_TRANSPARENT)?;
        c.add_event(flip, EV_CLICK, handler::FLIP)?;
        c.add_event(change, EV_CLICK, handler::CHANGE)?;
        c.flags(flip, HIGHLIGHTS, 0)?;
        c.flags(change, HIGHLIGHTS, 0)?;
    }
    c.load(at::END_TURN, "BTN_XTEXT", Class::Button)?;
    c.load(at::STAND, "BTN_YTEXT", Class::Button)?;
    c.w.tcall(F_STOP_LOAD, s, &[])?;
    for (off, h) in [(at::END_TURN, handler::END_TURN), (at::STAND, handler::STAND), (at::PLAY_ZONE, handler::PLAY_ZONE), (at::FLIP_ZONE, handler::FLIP_ZONE), (FORFEIT, handler::FORFEIT)] {
        c.add_event(off, EV_CLICK, h)?;
    }
    for off in [at::END_TURN, at::STAND, at::PLAY_ZONE, at::FLIP_ZONE, FORFEIT] {
        c.flags(off, HIGHLIGHTS, 0)?;
    }
    outside(c.w, Outside::OpponentName { id: opponent })?;
    // End Turn's and Stand's texts: CSWGuiText::GetIdealHeight over the button's height ( of
    // its extent): SetAlignment(10) on its text parameters.
    for off in [at::END_TURN, at::STAND] {
        let text = s + off + tsl_gui::obj::button::TEXT;
        let ideal = c.w.vcall(text, 8, &[])? as i32;
        if ideal > c.w.ri32(s + off + 0x10)? {
            c.w.tcall(F_SET_ALIGNMENT, text + 0x18, &[10])?;
        }
    }
    c.w.w8(s + tsl_gui::obj::panel::SUFFIX, 2)?;
    c.w32(at::STARTER, 1)?;
    outside(c.w, Outside::Glyph { control: s + FORFEIT })?;
    Ok(c.built)
}

/// The members the constructor makes, by offset and class (from the constructor's member list, not from the loads), for
/// a comparison that covers the members no load reaches (the two zones).
pub fn members() -> Vec<(u32, Class)> {
    let mut out = Vec::new();
    for off in [PLR_NAME, NPC_NAME, PLR_TOTAL, NPC_TOTAL, PLR_SIDEDECK, NPC_SIDEDECK, PLR_TURN, NPC_TURN] {
        out.push((off, Class::Label));
    }
    for base in [PLR_SCORE, NPC_SCORE] {
        for i in 0..3 {
            out.push((base + i * LABEL, Class::Label));
        }
    }
    for (base, n) in [(at::PLR_BOARD, 9), (at::HAND, 4), (at::NPC_BOARD, 9), (at::NPC_HAND, 4)] {
        for i in 0..n {
            out.push((base + i * at::CARD, Class::Button));
            out.push((base + i * at::CARD + CARD_LABEL, Class::Label));
        }
    }
    for base in [at::FLIP, at::CHANGE] {
        for i in 0..4 {
            out.push((base + i * at::BUTTON, Class::Button));
        }
    }
    out.push((FORFEIT, Class::Button));
    for off in [at::FLIP_ICON, at::FLIP_LEGEND, at::CHANGE_ICON, at::CHANGE_LEGEND] {
        out.push((off, Class::Label));
    }
    for off in [at::END_TURN, at::STAND, at::PLAY_ZONE, at::FLIP_ZONE] {
        out.push((off, Class::Button));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The members fit the object and do not overlap.
    #[test]
    fn the_members_fit_the_object() {
        let size = |c: Class| match c {
            Class::Label => 0x148,
            _ => 0x1d0,
        };
        let mut spans: Vec<(u32, u32)> = members().into_iter().map(|(o, c)| (o, o + size(c))).collect();
        spans.sort();
        for w in spans.windows(2) {
            assert!(w[0].1 <= w[1].0, "{:#x?} overlaps {:#x?}", w[0], w[1]);
        }
        assert!(spans.last().unwrap().1 <= MESSAGE_BOX);
        const { assert!(at::TUTORIAL + 0x9d8 == TUTORIAL_ENABLED) };
    }
}
