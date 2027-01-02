//! The other in-game screens standalone: the journal (CSWGuiInGameJournal, journal_p.gui:
//! 0x7fae60) with its messages (CSWGuiInGameMessages, messages_p.gui:, which the
//! journal's constructor makes and its BTN_MESSAGES puts up), the map (CSWGuiInGameMap
//! map_p.gui) and the options:
//! their constructors' loads and what their OnPanelAdded fills, from the save's party table
//! (the message logs, the journal) and the simulation's area.

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{control, navigable};
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};
use tsl_net::client::message_log::MessageLog;

use crate::gui::ResHost;
use crate::gui_menu::{self, Act, Ctx, Panel, Rows, Screen, TextBox};
use crate::gui_options::Kind;
use crate::menu_data;

// --- messages ---------------------------------------------------------------------------------------

pub struct Messages {
    pub(crate) p: Panel,
    dialog: Rows,
    feedback: Rows,
    combat: Rows,
    /// The in-game GUI's byte : the mode shown (0 dialogue, 1 feedback, 2 combat, 3 effects), kept across openings.
    mode: usize,
    /// : how far the hidden key sequence has got.
    sequence: tsl_render::messages_screen::Sequence,
    /// The conversation lines of this session (the viewer's), after the save's.
    pub session: Vec<(String, String)>,
}

thread_local! {
    /// The feedback and combat lines this session appended (AddFeedbackMessage, tsl-render's
    /// feedback.rs, through feedback_play.rs), after the saved game's: the in-game GUI's buffers as the screen reads them.
    static SESSION: std::cell::RefCell<(Vec<tsl_render::feedback::Line>, Vec<tsl_render::feedback::Line>)> = const { std::cell::RefCell::new((Vec::new(), Vec::new())) };
}

/// A line AddFeedbackMessage handed the in-game GUI (AppendToMsgBuffer: the feedback buffer; : the combat
/// buffer), kept as the buffer keeps it (`feedback::append`).
pub fn session_append(buffer: tsl_render::feedback::Buffer, line: tsl_render::feedback::Line) {
    SESSION.with(|s| {
        let mut s = s.borrow_mut();
        let list = match buffer {
            tsl_render::feedback::Buffer::Feedback => &mut s.0,
            tsl_render::feedback::Buffer::Combat => &mut s.1,
        };
        tsl_render::feedback::append(list, line);
    });
}

/// The feedback buffer's lines this session appended (what the messages screen's feedback mode lists after the save's).
#[cfg(test)]
pub fn session_feedback() -> Vec<tsl_render::feedback::Line> {
    SESSION.with(|s| s.borrow().0.clone())
}

/// : the pad's glyph before the button's text (its CExoString; gui_options.rs
/// `hint`'s steps).
fn glyph(w: &mut MemWorld<ResHost>, _this: u32, args: &[u32]) -> Res<u32> {
    let (button, letter) = (args.first().copied().unwrap_or(0), args.get(1).copied().unwrap_or(0) as u8);
    let params = gui_menu::text_params(Class::Button, button);
    let now = w.exo_get(params)?;
    gui_menu::set_text_at(w, params, &tsl_items::create::hinted(letter, &now))?;
    Ok(0)
}

/// allocator: the GUI world's allocation (the pools' blocks).
fn new_array(w: &mut MemWorld<ResHost>, _this: u32, args: &[u32]) -> Res<u32> {
    w.alloc(args.first().copied().unwrap_or(0))
}

/// The screen's virtual method: CSWGuiPanel::virtual method, its first step; the rest
/// (the logs, the mode's builder, the tutorial) is `Messages::fill`'s, which the menu runs as the screen comes up.
fn panel_added_own(w: &mut MemWorld<ResHost>, this: u32, _args: &[u32]) -> Res<u32> {
    w.tcall(tsl_render::messages_ctor::callee::PANEL_ADDED, this, &[])
}

/// The screen's virtual method: CSWGuiPanel::HandleInputEvent, its last step; the keys before it are
/// `Messages::input`'s (messages_screen.rs `input`).
fn handle_input_own(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, this, args)
}

thread_local! {
    /// The party, its character 0 and that character's server creature the effects mode asks for, in the GUI's memory
    /// (`Messages::effects` lays them out before the builder runs).
    static EFFECTS: std::cell::Cell<(u32, u32, u32)> = const { std::cell::Cell::new((0, 0, 0)) };
}

/// CSWGuiLabelHilight's deleting destructor: calls it on the rows a list owns. The GUI world
/// keeps their memory.
const ROW_DELETE: u32 = 0x0075_8a00;

/// CClientExoApp::GetSWParty, CSWParty::GetCharacter(n) (character 0 only) and CSWCCreature::GetServerCreature (the
/// character's), as `EFFECTS` holds them.
fn sw_party(_w: &mut MemWorld<ResHost>, _this: u32, _args: &[u32]) -> Res<u32> {
    Ok(EFFECTS.with(|e| e.get().0))
}

fn party_character(_w: &mut MemWorld<ResHost>, _this: u32, args: &[u32]) -> Res<u32> {
    Ok(if args.first().copied().unwrap_or(0) == 0 { EFFECTS.with(|e| e.get().1) } else { 0 })
}

fn server_creature(_w: &mut MemWorld<ResHost>, this: u32, _args: &[u32]) -> Res<u32> {
    let (_, character, server) = EFFECTS.with(|e| e.get());
    Ok(if this != 0 && this == character { server } else { 0 })
}

/// CTlkTable::GetSimpleString(out, strref): the talk table's text into the out CExoString.
fn simple_string(w: &mut MemWorld<ResHost>, _this: u32, args: &[u32]) -> Res<u32> {
    let (out, strref) = (args.first().copied().unwrap_or(0), args.get(1).copied().unwrap_or(0));
    let text = w.host.talk(strref);
    w.exo_init(out, &text)?;
    Ok(out)
}

/// CExoString's default constructor, operator=(CExoString const &) and destructor over the GUI world's strings.
fn exo_ctor(w: &mut MemWorld<ResHost>, this: u32, _args: &[u32]) -> Res<u32> {
    w.write(this, &[0; 8])?;
    Ok(this)
}

fn exo_assign(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    let text = w.exo_get(args.first().copied().unwrap_or(0))?;
    w.exo_set(this, Some(&text))?;
    Ok(this)
}

fn exo_dtor(w: &mut MemWorld<ResHost>, this: u32, _args: &[u32]) -> Res<u32> {
    w.exo_drop(this)?;
    Ok(0)
}

fn row_delete(_w: &mut MemWorld<ResHost>, this: u32, _args: &[u32]) -> Res<u32> {
    Ok(this)
}

impl Messages {
    /// CSWGuiInGameMessages' constructor into the GUI's memory: the screen's
    /// dispatch table put there first, and the slots and handlers whose work is this screen's (`fill`, `input`, `clicked`) answered
    /// by the framework's parts of them. The three logs' rows are the constructor's pools (feedback, dialogue, combat, 64
    /// each); the effects lists' rows are made by the effects mode (`effects`).
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<Messages> {
        use tsl_render::messages_ctor::{self as port, handler};
        port::prepare(w)?;
        w.extra.insert(port::F_OPERATOR_NEW_ARRAY, new_array);
        w.extra.insert(port::F_GLYPH, glyph);
        w.extra.insert(port::SLOT_PANEL_ADDED, panel_added_own);
        w.extra.insert(port::SLOT_HANDLE_INPUT, handle_input_own);
        for f in [port::DESTRUCTOR, handler::EXIT, handler::MODE] {
            w.extra.insert(f, gui_menu::answers_nothing);
        }
        let m = w.manager;
        let at = w.ccall(tsl_gui::addr::OPERATOR_NEW, &[port::SIZE])?;
        let built = port::construct(w, at, m)?;
        let types = gui_menu::control_types(&mut w.host, "messages_p");
        let controls = built
            .loads
            .iter()
            .filter(|l| types.iter().any(|t| t.0.eq_ignore_ascii_case(&l.tag)))
            .filter_map(|l| l.offset.map(|o| (l.tag.clone(), l.class, at + o)))
            .collect();
        w.reset_scratch();
        let p = Panel { panel: at, controls };
        let pool = |k: usize| (0..port::POOL_ROWS).map(|i| built.row(k, i)).filter(|_| built.pools[k] != 0).collect::<Vec<u32>>();
        let rows = |w: &mut MemWorld<ResHost>, tag: &str| Rows::new(w, p.get(tag).unwrap_or(0), Class::LabelHilight, 0);
        let (feedback, dialog, combat) = (rows(w, "LB_MESSAGES").pooled(pool(0)), rows(w, "LB_DIALOG").pooled(pool(1)), rows(w, "LB_COMBAT").pooled(pool(2)));
        Ok(Messages { p, dialog, feedback, combat, mode: 0, sequence: Default::default(), session: Vec::new() })
    }

    fn lists(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let table = cx.runner.server.party.table.clone();
        let mut buffers = match table.as_ref() {
            Some(t) => MessageLog::from_saved(
                t.feedback_log.iter().map(String::as_str),
                t.dialogue_log.iter().map(|(speaker, line)| (speaker.as_str(), line.as_str())),
                t.combat_log.iter().map(String::as_str),
            ),
            None => MessageLog::new(),
        };
        for (speaker, line) in &self.session {
            buffers.append_to_dialog_buffer(line, speaker);
        }
        // The feedback and combat lines this session appended (AddFeedbackMessage through feedback_play.rs), after the
        // save's, as AppendToMsgBuffer and take them.
        SESSION.with(|s| {
            let s = s.borrow();
            for l in &s.0 {
                buffers.append_to_msg_buffer(&tsl_formats::text::decode(&l.text), l.channel, l.flag);
            }
            for l in &s.1 {
                buffers.append_to_combat_buffer(&tsl_formats::text::decode(&l.text), l.channel, l.flag);
            }
        });
        let player = cx.player;
        let parse = |w: &mut MemWorld<ResHost>, t: &[u8]| menu_data::parsed(&mut w.host, t, player);
        let mut dialog: Vec<Vec<u8>> = Vec::new();
        for e in buffers.dialog_buffer() {
            let (line, speaker) = (crate::gui_dialog::bytes_of(&e.text), crate::gui_dialog::bytes_of(&e.speaker));
            dialog.push(tsl_render::feedback::dialog_text(&line, &speaker, |t| parse(w, t)));
        }
        self.dialog.set_wrapped(w, &dialog, false)?;
        let mut counts = Vec::new();
        for (mode, rows) in [(1usize, &mut self.feedback), (2, &mut self.combat)] {
            let entries = if mode == 1 { buffers.message_buffer() } else { buffers.combat_buffer() };
            let (mut lines, mut colours) = (Vec::new(), Vec::new());
            for e in entries {
                lines.push(tsl_render::feedback::log_text(&crate::gui_dialog::bytes_of(&e.text), |t| parse(w, t)));
                colours.push(tsl_render::feedback::log_color(e.color).map(f32::from_bits));
            }
            rows.set_wrapped(w, &lines, false)?;
            for (r, c) in rows.rows.iter().zip(&colours) {
                gui_menu::set_color_at(w, gui_menu::text_params(Class::LabelHilight, *r), *c)?;
            }
            counts.push((lines.len(), lines.last().map(|l| String::from_utf8_lossy(l).into_owned()).unwrap_or_default()));
        }
        let last = dialog.last().map(|l| String::from_utf8_lossy(l).into_owned()).unwrap_or_default();
        cx.log.push(format!("messages: dialog, {} lines; last: {last}", dialog.len()));
        cx.log.push(format!("messages: feedback, {} lines; last: {}", counts[0].0, counts[0].1));
        cx.log.push(format!("messages: combat, {} lines; last: {}", counts[1].0, counts[1].1));
        Ok(())
    }

    fn effects(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        use tsl_render::messages_ctor as port;
        let leader = menu_data::party(cx.runner).first().copied();
        let list = leader.map(|id| crate::hud_frame::effect_icon_list_of(cx.runner, id)).unwrap_or_default();
        let n = list.len() as u32;
        let entries = w.alloc(0x24 * n.max(1))?;
        let data = w.alloc(4 * n.max(1))?;
        for (i, e) in list.iter().enumerate() {
            let at = entries + 0x24 * i as u32;
            let name = cx.tables.int(&w.host, "effecticon", i32::from(e.icon as i16), "NameStrRef").map(|v| v as u32).unwrap_or(0);
            w.w32(at + 0x14, u32::from(e.good))?;
            w.w32(at + 0x20, name)?;
            w.w32(data + 4 * i as u32, at)?;
        }
        let server = w.alloc(0x1100)?;
        w.w32(server + 0xffc, data)?;
        w.w32(server + 0x1000, n)?;
        let character = if leader.is_some() { w.alloc(0x10)? } else { 0 };
        let party = w.alloc(0x10)?;
        EFFECTS.with(|e| e.set((party, character, server)));
        let stands: [(u32, tsl_gui::mem::Extra<ResHost>); 8] = [
            (port::callee::GET_SW_PARTY, sw_party),
            (port::callee::GET_CHARACTER, party_character),
            (port::callee::GET_SERVER_CREATURE, server_creature),
            (port::callee::GET_SIMPLE_STRING, simple_string),
            (port::callee::EXO_CTOR, exo_ctor),
            (port::callee::EXO_ASSIGN, exo_assign),
            (port::callee::EXO_DTOR, exo_dtor),
            (ROW_DELETE, row_delete),
        ];
        for (f, run) in stands {
            w.extra.insert(f, run);
        }
        let apps = w.r32(port::APP_MANAGER)?;
        let app = w.r32(apps + 4)?;
        let internal = w.r32(app + 4)?;
        let kept = w.r32(internal + 0x40)?;
        let gui = if kept != 0 { kept } else { w.alloc(0x1000)? };
        w.w32(internal + 0x40, gui)?;
        w.w8(gui + port::GUI_MODE, self.mode as u8)?;
        let done = port::effects(w, self.p.panel);
        w.w32(internal + 0x40, kept)?;
        w.reset_scratch();
        done?;
        // Each list's rows and whether it owns them.
        let mut state = |tag: &str| -> Res<(i32, bool)> {
            match self.p.get(tag) {
                Some(l) => Ok((w.ri32(l + tsl_gui::obj::listbox::ITEM_COUNT)?, w.r32(l + tsl_gui::obj::listbox::FLAGS)? & tsl_gui::obj::listbox::OWNS_ITEMS != 0)),
                None => Ok((0, false)),
            }
        };
        let (good, bad) = (state("LB_EFFECTS_GOOD")?, state("LB_EFFECTS_BAD")?);
        let owns = [good, bad].iter().filter(|s| s.0 > 0).all(|s| s.1);
        let (good, bad) = (good.0, bad.0);
        let how = if good + bad == 0 { "no rows" } else if owns { "new rows, owned by the lists" } else { "new rows" };
        cx.log.push(format!("messages: effects, {good} good and {bad} bad"));
        Ok(())
    }

    fn show_mode(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let mode = self.mode as u8;
        // The effects mode's builder sets the lists and the buttons itself.
        if mode == 3 {
            return self.effects(w, cx);
        }
        for (tag, on) in tsl_render::messages_screen::LISTS.iter().zip(tsl_render::messages_screen::shown_lists(mode)) {
            gui_menu::set_visible(w, &self.p, tag, on)?;
        }
        for (tag, colour) in tsl_render::messages_screen::BUTTONS.iter().zip(tsl_render::messages_screen::button_colours(mode)) {
            gui_menu::set_default_color(w, &self.p, tag, colour.map(f32::from_bits))?;
        }
        if let Some(list) = tsl_render::messages_screen::activates_list(mode).and_then(|t| self.p.get(t)) {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[list, 0])?;
            w.reset_scratch();
        }
        Ok(())
    }

    /// virtual method: CSWGuiPanel::virtual method, the three lists rebuilt, the mode's builder, and the
    /// tutorial 0xc.
    fn fill(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.lists(w, cx)?;
        self.show_mode(w, cx)?;
        cx.log.push("messages: tutorial 12".to_string());
        Ok(())
    }
}

impl Screen for Messages {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.fill(w, cx)
    }

    /// virtual method, on a press: the close keys mark the panel for removal (the journal takes it down), 0x2a plays
    /// sound 1 and changes to the next living member, 0x2f and 0x30 step the mode and run its builder; then
    /// the hidden sequence is watched, and the event goes to the panel.
    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        use tsl_render::messages_screen::InputEffect;
        // The viewer's arrow keys arrive as EV_LEFT and EV_RIGHT; the screen's own events for them are 0x2f and 0x30.
        let event = match event {
            gui_menu::EV_LEFT => 0x2f,
            gui_menu::EV_RIGHT => 0x30,
            e => e,
        };
        let mut state = tsl_render::messages_screen::State { gui_mode: self.mode as u8, local_mode: self.mode as u32, flags: 0, sequence: self.sequence };
        let mut act = Act::Pass;
        for effect in tsl_render::messages_screen::input(&mut state, event, 1) {
            match effect {
                // The sound and the change of character are the menu's (`Act::NextLiving`).
                InputEffect::PlayGuiSound(_) => {}
                InputEffect::ChangeCharacter { .. } => act = Act::NextLiving,
                InputEffect::ShowMode => {
                    self.mode = state.local_mode as usize;
                    self.show_mode(w, cx)?;
                    act = Act::Done;
                }
                InputEffect::Append { text, channel, flag } => {
                    // The line AppendToMsgBuffer takes, then = 1 (the navigate camera).
                    let kept = tsl_render::feedback::Line { text: text.clone().into_bytes(), channel, flag };
                    session_append(tsl_render::feedback::Buffer::Feedback, kept);
                    cx.log.push(format!("messages: the sequence 0x2a 0x2f 0x27 0x2a: {text:?} appended to the feedback buffer, = 1"));
                }
                InputEffect::NavigateCamera => cx.requests.push(gui_menu::Request::NavigateCamera),
                // does nothing; the panel's own handler is the caller's (the journal's, the menu's).
                InputEffect::RefreshLists(_) | InputEffect::Panel(..) => {}
            }
        }
        self.sequence = state.sequence;
        Ok(act)
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        let tag = self.p.tag(c).unwrap_or("").to_string();
        if tag == "BTN_EXIT" {
            return Ok(Act::Close);
        }
        if let Some(i) = tsl_render::messages_screen::BUTTONS.iter().position(|b| *b == tag) {
            self.mode = i;
            self.show_mode(w, cx)?;
        }
        Ok(Act::Done)
    }
}

// --- map ----------------------------------------------------------------------------------------------

const MAP_LOADS: [(&str, u32); 12] = [
    ("LBL_Map", 0),
    ("LBL_MapNote", 1),
    ("LBL_Area", 1),
    ("BTN_EXIT", 1),
    ("BTN_UP", 1),
    ("BTN_DOWN", 1),
    ("LBL_BAR1", 1),
    ("LBL_BAR2", 1),
    ("LBL_BAR3", 1),
    ("LBL_BAR4", 1),
    ("LBL_BAR5", 1),
    ("LBL_TITLE", 1),
];

pub struct Map {
    p: Panel,
    map_added: bool,
    /// CSWGuiMapHider's data (map_hider.rs) as of the last OnPanelAdded.
    hider: crate::map_hider::Hider,
    /// The CSWGuiMapHider itself (tsl_render::gui_maphider: its constructor and Draw, ported) in the GUI's
    /// memory.
    hider_object: u32,
    /// The picture in the GUI's memory: OnPanelAdded gives it its extent and
    /// image, virtual method draws it in the viewport under the hider.
    image: u32,
    /// The Return to Ebon Hawk reason and flags as the last OnPanelAdded left them.
    pub ret: crate::map_return::State,
}

impl Map {
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<Map> {
        let p = gui_menu::build(w, "map_p", &MAP_LOADS)?;
        let hider_object = crate::map_hider::new_object(w)?;
        w.wbits(hider_object + tsl_gui::obj::control::FLAGS, tsl_gui::obj::control::VISIBLE, 0)?;
        let image = crate::map_hider::new_image(w)?;
        // : the pad's B glyph and a space before the text.
        let exit = gui_menu::text_of(w, Class::Button, p.get("BTN_EXIT").unwrap_or(0));
        gui_menu::set_text(w, &p, "BTN_EXIT", tsl_render::gamepad_text::with_glyph(&exit, b'b').as_bytes())?;
        for tag in ["BTN_UP", "BTN_DOWN"] {
            if let Some(b) = p.get(tag) {
                w.wbits(b + tsl_gui::obj::control::FLAGS, tsl_gui::obj::control::HIGHLIGHTS, 0)?;
                w.tcall(gui_menu::F_BORDER_SET_PULSING, b + tsl_gui::obj::button::HILIGHT + tsl_gui::obj::border::PARAMS, &[1, 0, 1])?;
                w.reset_scratch();
            }
        }
        Ok(Map { p, map_added: false, hider: Default::default(), hider_object, image, ret: Default::default() })
    }

    /// The 640 x 480 offset of virtual method and virtual method (ingamemap_lifted::offset): none for a stretched panel
    /// `(manager - 640 x 480) / 2` for one that is not.
    fn offset(&self, w: &mut MemWorld<ResHost>) -> (i32, i32) {
        use tsl_gui::world::Mem as _;
        let stretched = w.r32(self.p.panel + tsl_gui::obj::panel::FLAGS).map_or(true, |f| f & tsl_gui::obj::panel::SCALED != 0);
        let m = w.manager;
        let size = (w.r16(m + tsl_gui::obj::manager::WIDTH).unwrap_or(800) as i16, w.r16(m + tsl_gui::obj::manager::HEIGHT).unwrap_or(600) as i16);
        if stretched { (0, 0) } else { ((i32::from(size.0) - 0x280) / 2, (i32::from(size.1) - 0x1e0) / 2) }
    }
}

fn map_picture_resref(map_disabled: bool, has_map: bool, module: &[u8]) -> ([u8; 16], u32) {
    let pack = |src: &[u8]| -> [u8; 16] {
        let mut out = [0u8; 16];
        let n = src.len().min(16);
        out[..n].copy_from_slice(&src[..n]);
        out
    };
    if map_disabled {
        return (pack(b"LBL_STATIC"), 0);
    }
    if !has_map {
        return (pack(b"lbl_mapm28aa"), 0);
    }
    let mut name = b"lbl_map".to_vec();
    name.extend(module.iter().take(16).take_while(|&&b| b != 0));
    (pack(&name), 1)
}

/// SetMapNote: an empty note is the empty text; else the talk table's 0x15d ("Map Note"), ": " and the
/// note, as CExoString operator+ joins them.
pub fn map_note_text(label: &[u8], note: &[u8]) -> Vec<u8> {
    if note.is_empty() {
        return Vec::new();
    }
    let mut out = label.to_vec();
    out.extend_from_slice(b": ");
    out.extend_from_slice(note);
    out
}

impl Map {
    /// SetMapNote on LBL_MapNote.
    fn set_map_note(&self, w: &mut MemWorld<ResHost>, note: &[u8]) -> Res<()> {
        let label = menu_data::gui_string(&w.host, 0x15d);
        gui_menu::set_text(w, &self.p, "LBL_MapNote", &map_note_text(&label, note))
    }

    fn step(&mut self, w: &mut MemWorld<ResHost>, forward: bool) -> Res<()> {
        let m = w.manager;
        let _ = w.tcall(0x0041_22a0, m, &[1]);
        w.reset_scratch();
        if let Some(text) = self.hider.step(forward).map(|n| n.text.clone()) {
            self.set_map_note(w, &text)?;
        }
        Ok(())
    }

    /// The left button released over the hider: HitCheckMouse of the mouse, and on a pool button
    /// (its event 0x27): SetMapNote with the waypoint's text, the waypoint made the current note
    /// the screen's virtual method with 0.001 seconds, the manager's HandleMouseMove. The current
    /// note's own button has no handler. Returns the id of the note clicked.
    fn click_note(&mut self, w: &mut MemWorld<ResHost>) -> Res<Option<u32>> {
        use tsl_gui::world::Mem as _;
        let (Some(label), panel) = (self.p.get("LBL_Map"), self.p.panel) else { return Ok(None) };
        let (e, pe) = (w.rext(label + tsl_gui::obj::control::EXTENT)?, w.rext(panel + tsl_gui::obj::panel::EXTENT)?);
        let m = w.manager;
        let (mx, my) = (w.r32(m + tsl_gui::obj::manager::MOUSE_X)? as i32, w.r32(m + tsl_gui::obj::manager::MOUSE_Y)? as i32);
        let width = w.r16(m + tsl_gui::obj::manager::WIDTH).map_or(800, |v| v as i16 as i32);
        let height = w.r16(m + tsl_gui::obj::manager::HEIGHT).map_or(600, |v| v as i16 as i32);
        // The ratios Draw placed the buttons with (the manager's size over 800 x 600), and the hider's extent
        // (OnPanelAdded's) at LBL_Map's place.
        let ratio = crate::map_hider::ratios((width, height));
        let (hw, hh) = crate::map_hider::extent(ratio);
        // virtual method (ingamemap_lifted::hit_check) takes the 640 x 480 offset of an unstretched panel off the mouse.
        let (ox, oy) = self.offset(w);
        let hit = self.hider.hit_check([pe.left + e.left, pe.top + e.top, hw, hh], mx - ox, my - oy, ratio, crate::gui_menu::gui_scale(width));
        let Some(button) = hit.filter(|b| b.pool.is_some()) else { return Ok(None) };
        let (id, text) = (self.hider.notes[button.note].id, self.hider.notes[button.note].text.clone());
        self.set_map_note(w, &text)?;
        self.hider.make_current(id);
        Ok(Some(id))
    }
}

impl Screen for Map {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let in_m074 = crate::map_hider::runner_in_module_074(cx.runner);
        let area = if in_m074 {
            crate::map_hider::ensure_m074_minimap_texture(w);
            b"Citadel Station - Module 074 Hangar".to_vec()
        } else {
            menu_data::loc_text(&w.host, &cx.runner.server.area_header.name)
        };
        gui_menu::set_text(w, &self.p, "LBL_Area", &area)?;
        let entry = cx.runner.server.module.entry_area.trim();
        let module = if entry.is_empty() {
            cx.runner.server.module.name.to_ascii_lowercase()
        } else {
            entry.to_ascii_lowercase()
        };
        // The module's CSWSAreaMap has data exactly when LoadAreaHeader found its picture.
        let has_map = if in_m074 { true } else { w.host.texture_exists(&format!("lbl_map{module}")) };
        let disabled = crate::map_return::map_disabled(cx.runner);
        let (resref, flag) = if in_m074 {
            map_picture_resref(disabled, true, b"_m074")
        } else {
            map_picture_resref(disabled, has_map, module.as_bytes())
        };
        let picture = String::from_utf8_lossy(&resref[..resref.iter().position(|&b| b == 0).unwrap_or(16)]).into_owned();
        crate::map_hider::set_picture(w, self.image, &resref)?;
        if let Some(m) = self.p.get("LBL_Map")
            && !self.map_added
        {
            w.tcall(gui_menu::F_PANEL_ADD_CONTROL, self.p.panel, &[m])?;
            self.map_added = true;
        }
        // CSWSAreaMap as LoadAreaHeader sets it up and the save's explored bits fill it, the party's pixels
        // (UpdateMapData), and InitializeMapNotes' list: the area's waypoints with a map note.
        let found = flag != 0;
        self.hider = crate::map_hider::of_runner(w, cx.runner, found);
        crate::map_hider::panel_added(w, self.hider_object, found)?;
        let current = self.hider.current();
        let text = current.map(|i| self.hider.notes[i].text.clone()).unwrap_or_default();
        self.set_map_note(w, &text)?;
        let notes = self.hider.notes.len();
        w.reset_scratch();
        let world = crate::map_return::world_of(cx.runner);
        self.ret = crate::map_return::state(world);
        let why = match self.ret.reason {
            0 => "allowed".to_string(),
            r => format!("{r:#x} {:?}", String::from_utf8_lossy(&w.host.talk(r))),
        };
        cx.log.push(format!("map: {} ({picture}{}), {} map notes", String::from_utf8_lossy(&area), if has_map { "" } else { ": none for the module" }, notes));
        cx.log.push(format!(
            "map: return to the Ebon Hawk {why}, button {} (transit disabled {}, party together {}, an enemy sees the party {}, the Hawk {})",
            if self.ret.can_return() { "shown" } else { "not shown" },
            world.area_locked,
            world.together,
            world.enemy_sees,
            world.hawk
        ));
        cx.requests.push(gui_menu::Request::Tutorial { id: 0xd, args: [0x7f00_0000, 0x7f00_0000, 0] });
        Ok(())
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        match self.p.tag(c) {
            Some("BTN_EXIT") => Ok(Act::Close),
            Some("LBL_Map") => {
                if let Some(id) = self.click_note(w)? {
                    cx.log.push(format!("map: note {id:#x} is the current one"));
                }
                Ok(Act::Done)
            }
            // BTN_UP and BTN_DOWN beside the note's title step it as the keys do.
            Some("BTN_UP") => {
                self.step(w, false)?;
                Ok(Act::Done)
            }
            Some("BTN_DOWN") => {
                self.step(w, true)?;
                Ok(Act::Done)
            }
            _ => Ok(Act::Done),
        }
    }

    /// virtual method: up (0x31, 0x3d) and down (0x32, 0x3e) walk the notes ( /
    /// GUI sound 1) and SetMapNote shows the new one's text.
    fn input(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut Ctx, event: u32) -> Res<Act> {
        let forward = match event {
            0x31 | 0x3d => false,
            0x32 | 0x3e => true,
            _ => return Ok(Act::Pass),
        };
        self.step(w, forward)?;
        Ok(Act::Done)
    }

    /// The map screen's virtual method after the panel: a viewport over LBL_Map's
    /// extent (moved by the 640 x 480 offset of an unstretched panel) and in it the picture's Draw (the screen's
    /// CSWGuiImage) and CSWGuiMapHider::Draw (the port, tsl_render::gui_maphider), whose draws are the screen's.
    fn overlay(&self, w: &mut MemWorld<ResHost>) -> Vec<tsl_gui::mem::Draw> {
        use tsl_gui::world::Mem as _;
        let (Some(label), panel) = (self.p.get("LBL_Map"), self.p.panel) else { return Vec::new() };
        let (Ok(e), Ok(pe)) = (w.rext(label + tsl_gui::obj::control::EXTENT), w.rext(panel + tsl_gui::obj::panel::EXTENT)) else { return Vec::new() };
        let (ox, oy) = self.offset(w);
        crate::map_hider::draw_object(w, self.hider_object, Some(self.image), &self.hider, (pe.left + e.left + ox, pe.top + e.top + oy, e.width, e.height)).unwrap_or_default()
    }
}

// --- options ------------------------------------------------------------------------------------------

const OPTIONS_LOADS: [&str; 16] = [
    "BTN_LOADGAME", "BTN_SAVEGAME", "BTN_GAMEPLAY", "BTN_FEEDBACK", "BTN_AUTOPAUSE", "BTN_GRAPHICS", "BTN_SOUND", "BTN_QUIT", "LBL_TITLE", "LB_DESC", "BTN_EXIT", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3",
    "LBL_BAR4", "LBL_BAR5",
];
/// The buttons' descriptions.
const OPTION_DESCRIPTIONS: [(&str, u32); 8] = [
    ("BTN_LOADGAME", 0xa53c),
    ("BTN_SAVEGAME", 0xa53d),
    ("BTN_GAMEPLAY", 0xa521),
    ("BTN_FEEDBACK", 0x2147a),
    ("BTN_AUTOPAUSE", 0xa523),
    ("BTN_GRAPHICS", 0xbe2f),
    ("BTN_SOUND", 0xbe30),
    ("BTN_QUIT", 0xa53e),
];

pub struct Options {
    p: Panel,
    desc: TextBox,
    /// The Quit box BTN_QUIT asks for (taken by the menu, which puts it up).
    message: Option<gui_menu::Message>,
}

/// BTN_QUIT's box: its text (0xa56c) and its callback's token.
pub const QUIT_TEXT: u32 = 0xa56c;
pub const QUIT_CALLBACK: u32 = 0x008a_2010;

impl Options {
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<Options> {
        let loads: Vec<(&str, u32)> = OPTIONS_LOADS.iter().map(|t| (*t, 1)).collect();
        let mut p = gui_menu::build(w, "optionsingame_p", &loads)?;
        // Add side-by-side "Redemption" and "Mods" buttons directly beneath BTN_QUIT using the
        // exact vertical pitch between BTN_SOUND and BTN_QUIT (462..494 px, clear of LBL_BAR3 at
        // 505 px) so players can open KOTOR II // Redemption settings OR toggle Mods live from the
        // original in-game Options menu.
        if let (Some(btn_sound), Some(btn_quit)) = (p.get("BTN_SOUND"), p.get("BTN_QUIT")) {
            let s_ext = gui_menu::extent_of(w, btn_sound + control::EXTENT)?;
            let q_ext = gui_menu::extent_of(w, btn_quit + control::EXTENT)?;
            let pitch = (q_ext[1] - s_ext[1]).max(q_ext[3] + 4);
            let row_y = q_ext[1] + pitch;
            let gap = 8;
            let left_w = (q_ext[2] - gap) / 2;
            let right_w = q_ext[2] - gap - left_w;
            let red_ext = [q_ext[0], row_y, left_w, q_ext[3]];
            let mods_ext = [q_ext[0] + left_w + gap, row_y, right_w, q_ext[3]];

            let btn_red = w.new_control(Class::Button)?;
            let red_at = gui_menu::put_extent(w, red_ext)?;
            w.vcall(btn_red, gui_menu::V_INITIALIZE_LIKE, &[red_at, btn_sound, 1f32.to_bits()])?;
            gui_menu::set_text_at(w, gui_menu::text_params(Class::Button, btn_red), b"Redemption")?;
            w.tcall(gui_menu::F_PANEL_ADD_CONTROL, p.panel, &[btn_red])?;

            let btn_mods = w.new_control(Class::Button)?;
            let ext_at = gui_menu::put_extent(w, mods_ext)?;
            w.vcall(btn_mods, gui_menu::V_INITIALIZE_LIKE, &[ext_at, btn_sound, 1f32.to_bits()])?;
            gui_menu::set_text_at(w, gui_menu::text_params(Class::Button, btn_mods), b"Mods")?;
            w.tcall(gui_menu::F_PANEL_ADD_CONTROL, p.panel, &[btn_mods])?;

            // Link keyboard/gamepad navigation cleanly between Quit, Redemption, and Mods.
            w.w32(btn_quit + navigable::DOWN, btn_red)?;
            w.w32(btn_red + navigable::UP, btn_quit)?;
            w.w32(btn_red + navigable::DOWN, 0)?;
            w.w32(btn_red + navigable::LEFT, 0)?;
            w.w32(btn_red + navigable::RIGHT, btn_mods)?;
            w.w32(btn_mods + navigable::UP, btn_quit)?;
            w.w32(btn_mods + navigable::DOWN, 0)?;
            w.w32(btn_mods + navigable::LEFT, btn_red)?;
            w.w32(btn_mods + navigable::RIGHT, 0)?;
            w.reset_scratch();
            p.controls.push(("BTN_REDEMPTION".to_string(), Class::Button, btn_red));
            p.controls.push(("BTN_MODS".to_string(), Class::Button, btn_mods));
        }
        let desc = TextBox::new(w, p.get("LB_DESC").unwrap_or(0))?;
        Ok(Options { p, desc, message: None })
    }

    fn describe(&mut self, w: &mut MemWorld<ResHost>, tag: &str) -> Res<()> {
        if tag == "BTN_REDEMPTION" {
            return self.desc.set(
                w,
                b"Open the KOTOR II // Redemption menu to customize combat controls, gamepad layout, difficulty balance, and HUD options.",
            );
        }
        if tag == "BTN_MODS" {
            return self.desc.set(
                w,
                b"Enable or disable installed mods and engine overhauls, including live Redeemed Combat Action/Classic switching and detected TSLRCM content.",
            );
        }
        if let Some(&(_, strref)) = OPTION_DESCRIPTIONS.iter().find(|d| d.0 == tag) {
            self.desc.set_strref(w, strref)?;
        }
        Ok(())
    }
}

impl Screen for Options {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        if let Some(b) = self.p.get("BTN_LOADGAME") {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[b, 0])?;
            w.reset_scratch();
        }
        self.describe(w, "BTN_LOADGAME")?;
        cx.log.push("options: load, save, gameplay, feedback, autopause, graphics, sound, redemption, mods, quit".into());
        Ok(())
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        let tag = self.p.tag(c).unwrap_or("").to_string();
        if tag == "BTN_EXIT" {
            return Ok(Act::Close);
        }
        if tag == "BTN_REDEMPTION" {
            return Ok(Act::OpenRedemptionMenu);
        }
        // Load Game and Save Game: the save and load screen (gui_saveload.rs).
        if tag == "BTN_LOADGAME" || tag == "BTN_SAVEGAME" {
            return Ok(Act::SaveLoad(tag == "BTN_SAVEGAME"));
        }
        let kind = match tag.as_str() {
            "BTN_GAMEPLAY" => Some(Kind::Gameplay),
            "BTN_FEEDBACK" => Some(Kind::Feedback),
            "BTN_AUTOPAUSE" => Some(Kind::Autopause),
            "BTN_GRAPHICS" => Some(Kind::Graphics),
            "BTN_SOUND" => Some(Kind::Sound),
            "BTN_MODS" => Some(Kind::Mods),
            _ => None,
        };
        if let Some(kind) = kind {
            return Ok(Act::Options(kind));
        }
        // (on the press): the options written, then the in-game GUI's message box with
        // 0xa56c, Cancel allowed, the callback, added at 1, 1.
        if tag == "BTN_QUIT" {
            self.message = Some(gui_menu::Message { text: w.host.talk(QUIT_TEXT), cancel: true, token: QUIT_CALLBACK });
            return Ok(Act::SaveOptions);
        }
        if OPTION_DESCRIPTIONS.iter().any(|d| d.0 == tag) {
            cx.log.push(format!("options: {tag} (its screen isn't standalone yet)"));
        }
        Ok(Act::Done)
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut Ctx, c: u32) -> Res<()> {
        let tag = self.p.tag(c).unwrap_or("").to_string();
        self.describe(w, &tag)
    }

    fn take_message(&mut self) -> Option<gui_menu::Message> {
        self.message.take()
    }

    /// the Quit box's callback: with OK, the client's request
    /// to shut down to the main menu.
    fn answered(&mut self, _w: &mut MemWorld<ResHost>, cx: &mut Ctx, token: u32, ok: bool) -> Res<Act> {
        if token == QUIT_CALLBACK && ok {
            cx.requests.push(gui_menu::Request::ShutDownToMainMenu);
            cx.log.push("options: quit to the main menu".into());
        }
        Ok(Act::Done)
    }
}

#[cfg(test)]
mod m074_map_screen_tests {
    use super::*;

    #[test]
    fn full_area_map_switches_to_lbl_map_m074_inside_module_074_and_restores_outside() {
        let Some(game) = tsl_render::steam_install() else { return };
        let server = tsl_sim::server::Server::load_module(&game, "201tel").expect("load 201tel");
        let defs = tsl_sim::script::definitions(&game).expect("nwscript defs");
        let mut runner = tsl_sim::script::Runner::new(server, defs);
        let Some(&leader_id) = runner.server.party.creatures.first() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 800, 600).expect("gui world");
        let mut map_screen = Map::new(&mut w).expect("build map screen");

        // Move leader into Module 074 Outer Trade Concourse & open full Area Map (`M`).
        if let Some(area) = runner.server.area.as_mut() {
            area.set_position(
                tsl_world::ObjectId(leader_id),
                tsl_sim::citadel_hangar_shop::YARD_ENTRY_POS.map(f32::to_bits),
                false,
            );
        }
        let mut tables = menu_data::Tables::default();
        let player = crate::gui_dialog::Player::default();
        let mut options = crate::client_options::ClientOptions::default();
        let mut log = Vec::new();
        let mut requests = Vec::new();
        let mut cx = Ctx {
            runner: &mut runner,
            tables: &mut tables,
            player: &player,
            member: leader_id,
            log: &mut log,
            requests: &mut requests,
            options: &mut options,
        };
        map_screen.opened(&mut w, &mut cx).expect("open M074 area map");
        assert!(map_screen.hider.map.as_ref().is_some_and(|m| m.has_map()));
        assert_eq!(map_screen.hider.notes.len(), 5, "Module 074 full Area Map must expose 5 POI notes");
        assert!(log.iter().any(|l| l.contains("lbl_map_m074")), "expected lbl_map_m074 in log: {log:?}");
        let draws = map_screen.overlay(&mut w);
        assert!(
            draws.iter().any(|d| matches!(d, tsl_gui::mem::Draw::Image { name, .. } if name == crate::map_hider::M074_MAP_TEXTURE.as_bytes())),
            "full Area Map overlay must draw lbl_map_m074"
        );
        assert!(
            draws.iter().any(|d| matches!(d, tsl_gui::mem::Draw::Image { name, .. } if name == b"mm_barrow")),
            "full Area Map overlay must draw party leader arrow inside Module 074"
        );

        // Return leader to retail 201tel Docking Module 126 & re-open full Area Map (`M`).
        if let Some(area) = runner.server.area.as_mut() {
            area.set_position(
                tsl_world::ObjectId(leader_id),
                tsl_sim::citadel_hangar_shop::PORT_201_RETURN.map(f32::to_bits),
                false,
            );
        }
        log.clear();
        requests.clear();
        let mut cx2 = Ctx {
            runner: &mut runner,
            tables: &mut tables,
            player: &player,
            member: leader_id,
            log: &mut log,
            requests: &mut requests,
            options: &mut options,
        };
        map_screen.opened(&mut w, &mut cx2).expect("open retail 201tel area map");
        assert!(log.iter().any(|l| l.contains("lbl_map201tel")), "expected lbl_map201tel after exiting M074: {log:?}");
        let draws2 = map_screen.overlay(&mut w);
        assert!(
            draws2.iter().any(|d| matches!(d, tsl_gui::mem::Draw::Image { name, .. } if name == b"lbl_map201tel")),
            "full Area Map overlay must restore lbl_map201tel outside Module 074"
        );
    }
}
