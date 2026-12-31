//! A `--play` session's feedback: what the simulation keeps for the player's client goes through the standalone client code
//! (tsl-render's feedback.rs and floaty.rs) into the messages screen's logs and the HUD's floating texts.
//!
//! - The party's `CSWSCreature::SendFeedbackMessage(message, data)` calls (tsl-sim party_world.rs `Call::Feedback`:
//! experience gained 0x8f, lost 0xb7, a level up 0xb) reach the game's client as CC kind 0xb, whose case puts the
//! integer in the data object's slot 0 (tsl-net cc_text's `feedback_data`) and calls AddFeedbackMessage(sub, data
//! ""): `feedback::add_feedback_message` over [`Host`] here, its line into the session's buffers (gui_screens.rs
//! `session_append`), which the messages screen shows after the saved game's.
//! - The combat's notes to the client (the damage the player's creature took, a heal, a miss; tsl-sim keeps
//! them in `client_notes`) go through `floaty::client_note` and the HUD's list, each text a
//! label of the GUI drawn in a viewport over the HUD's panel as CSWGuiBlackenedLabel::Draw draws it: four
//! times in black a pixel off each diagonal, then in its colour.
//!
//! The host's answers are the standalone's: the talk table with the session's custom tokens (ParseStr's substitution:
//! menu_data::parsed), the simulation's objects for the names (`feedback::object_name`), its doors and placeables and
//! the 2DAs for case 0xd. Case 0xd's locked sound goes to the viewer's sound (`play_one_shot`, only with --sound) and
//! SetFeedbackInfo's text is kept with its 5000 ms (`set_feedback_info`, counted down by the world's time) for the target
//! menu's name.

use std::collections::HashMap;

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::control;
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};
use tsl_render::feedback::{self, Buffer, ClientObject, Column, Door, FeedbackHost, FeedbackObject, MessageData, NameSource, OneShot, Placeable, TokenTable};
use tsl_render::floaty::{self, CameraView, Floaties, Floaty, Note, NoteHost, ObjectView};
use tsl_sim::Thing;
use tsl_sim::script::Runner;
use tsl_world::ObjectId;

use crate::gui::ResHost;
use crate::gui_dialog::Player;
use crate::gui_menu::{self, text_params};
use crate::menu_data::{self, Tables};

const V_SET_EXTENT: u32 = 0x04;
const V_DRAW: u32 = 0x38;
const V_TEXT_DRAW: u32 = 0x0c;
const AUR_OPEN_VIEWPORT: u32 = 0x0047_9460;
const AUR_CLOSE_VIEWPORT: u32 = 0x0047_99c0;
const LABEL_TEXT: u32 = tsl_gui::obj::label::TEXT;
const TEXT_EXTENT: u32 = 4;
const TEXT_COLOR: u32 = 0x34;

/// The session's feedback state.
#[derive(Default)]
pub struct Session {
    /// CTlkTable's custom tokens as AddFeedbackMessage sets them (they stay from one message to the next, as the
    /// table's do), and the CSWTlkTable's (sub-kinds 0x45 and 0x46 set theirs there; nothing reads them).
    tokens: HashMap<u32, String>,
    sw_tokens: HashMap<u32, Vec<u8>>,
    /// How many of the party's calls were taken.
    calls: usize,
    pub floaties: Floaties,
    /// Labels of texts that went, to use again.
    spare: Vec<u32>,
    tables: Tables,
    /// Live Blue / Red / Purple alignment gain HUD toasts observed from `summary_events` or direct hooks.
    pub alignment_toasts: feedback::AlignmentToastQueue,
    /// High-water mark into `runner.server.summary_events` so we mirror alignment gains non-destructively
    /// without stealing events from `gui_summary::StatusSummary`.
    seen_summary_events: usize,
}

#[derive(Default)]
struct FeedbackInfo {
    objects: HashMap<u32, (Vec<u8>, u32)>,
    last: Option<(u32, u32)>,
}

thread_local! {
    static FEEDBACK_INFO: std::cell::RefCell<FeedbackInfo> = std::cell::RefCell::new(FeedbackInfo::default());
    static HUD_ALIGNMENT_TOASTS: std::cell::RefCell<Vec<feedback::AlignmentGainToast>> = const { std::cell::RefCell::new(Vec::new()) };
    static HUD_UNDIVIDED_TIER: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// Pushes a Blue / Red / Purple alignment gain toast into the live HUD bridge drained each frame by
/// `RedeemedUiRenderer::draw_playtest`.
pub fn enqueue_hud_alignment_toast(toast: feedback::AlignmentGainToast) {
    HUD_ALIGNMENT_TOASTS.with(|q| q.borrow_mut().push(toast));
}

/// Drains all pending alignment gain toasts queued since the last HUD frame.
pub fn take_hud_alignment_toasts() -> Vec<feedback::AlignmentGainToast> {
    HUD_ALIGNMENT_TOASTS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

/// Publishes the active player's `tsl_sim::undivided::undivided_tier` (`0`, `1`, or `2`) so
/// `RedeemedUiRenderer` tints Undivided HUD bars/banners royal amethyst instead of Light Side blue.
pub fn set_hud_undivided_tier(tier: u8) {
    HUD_UNDIVIDED_TIER.with(|t| t.set(tier));
}

/// Reads the active player's current Undivided Force tier (`0` = pure Light/Dark/neutral, `1..=2` = Purple).
pub fn hud_undivided_tier() -> u8 {
    HUD_UNDIVIDED_TIER.with(std::cell::Cell::get)
}

pub fn set_feedback_info(id: u32, text: &[u8]) {
    FEEDBACK_INFO.with(|f| f.borrow_mut().objects.insert(id, (text.to_vec(), FEEDBACK_INFO_MS)));
}

/// SetFeedbackInfo's milliseconds (`mov dword ptr, 0x1388`).
pub const FEEDBACK_INFO_MS: u32 = 5000;

pub fn feedback_info(id: u32) -> (Vec<u8>, u32) {
    FEEDBACK_INFO.with(|f| f.borrow().objects.get(&id).cloned().unwrap_or_default())
}

pub fn feedback_info_frame(now: Option<(u32, u32)>, subtract: impl Fn((u32, u32), (u32, u32)) -> Option<(u32, u32)>) {
    FEEDBACK_INFO.with(|f| {
        let mut f = f.borrow_mut();
        let elapsed = match (now, f.last) {
            (Some(now), Some(last)) => subtract(now, last).map_or(0, |d| d.1),
            _ => 0,
        };
        f.last = now;
        for (_, left) in f.objects.values_mut() {
            if *left != 0 {
                // the game's compare: the time left less the elapsed, 0 when it is as many or more.
                *left = (*left).saturating_sub(elapsed);
            }
        }
    });
}

/// What AddFeedbackMessage asks, over the simulation and the GUI's resources.
struct Host<'a> {
    runner: &'a mut Runner,
    res: &'a mut ResHost,
    tables: &'a mut Tables,
    player: &'a Player,
    tokens: &'a mut HashMap<u32, String>,
    sw_tokens: &'a mut HashMap<u32, Vec<u8>>,
    pc: u32,
}

impl Host<'_> {
    /// GetGUIString: the talk table's text through ParseStr with the custom tokens set so far.
    fn parsed(&mut self, strref: u32) -> Vec<u8> {
        let text = self.res.talk(strref);
        let mut player = self.player.clone();
        player.custom.extend(self.tokens.iter().map(|(k, v)| (*k, v.clone())));
        menu_data::parsed(self.res, &text, &player)
    }

    fn table(&mut self, column: Column) -> (&'static str, &'static str) {
        match column {
            Column::DoorTypesSoundAppType => ("doortypes", "SoundAppType"),
            Column::GenericDoorsSoundAppType => ("genericdoors", "SoundAppType"),
            Column::PlaceablesSoundAppType => ("placeables", "SoundAppType"),
            Column::Locked => ("placeableobjsnds", "Locked"),
        }
    }

    /// object for an id: what the simulation has under it.
    fn client_object(&mut self, id: u32) -> Option<ClientObject> {
        let res = &*self.res;
        let loc = |l: &tsl_world::loc::Loc| menu_data::loc_text(res, l);
        let (creature, object) = {
            let area = self.runner.server.area.as_ref()?;
            let thing = area.objects.get(&ObjectId(id)).or_else(|| area.objects.get(&ObjectId(id & 0x7fff_ffff)))?;
            match thing {
                Thing::Creature(c) => (Some(c.data.object.id.0), None),
                Thing::Placeable(p) => (None, Some(ClientObject::Placeable { name: loc(&p.loc_name), appearance: p.appearance as i32 })),
                Thing::Door(d) => (None, Some(ClientObject::Door { name: loc(&d.loc_name) })),
                Thing::Item(i) => (None, Some(ClientObject::Item { name: loc(&i.localized_name) })),
                Thing::Trigger(t) => (None, Some(ClientObject::Trigger { name: loc(&t.loc_name) })),
                _ => (None, Some(ClientObject::Other)),
            }
        };
        match creature {
            // The client creature's stats name: the first and last names.
            Some(id) => {
                let (first, last, _) = tsl_sim::dialogue::creature_names(self.runner, id).unwrap_or_default();
                let name = if last.trim().is_empty() { first } else { format!("{first} {last}") };
                Some(ClientObject::Creature { name: crate::gui_dialog::bytes_of(&name) })
            }
            None => object,
        }
    }
}

/// answers for one id, gathered first (the object array's, the 2DA's StrRef, the talk table).
struct One<'a> {
    object: Option<ClientObject>,
    strref: i32,
    res: &'a ResHost,
}

impl NameSource for One<'_> {
    fn game_object(&self, _id: u32) -> Option<ClientObject> {
        self.object.clone()
    }
    /// The client's list of objects known by name only isn't kept by the standalone.
    fn listed_name(&self, _id: u32) -> Option<Vec<u8>> {
        None
    }
    fn placeable_strref(&self, _appearance: i32) -> i32 {
        self.strref
    }
    fn tlk(&self, strref: u32) -> Vec<u8> {
        self.res.talk(strref)
    }
}

impl FeedbackHost for Host<'_> {
    fn player_creature(&mut self) -> Option<u32> {
        (self.pc != tsl_nwscript::commands::INVALID).then_some(self.pc)
    }
    fn gui_string(&mut self, number: u32) -> Vec<u8> {
        self.parsed(number)
    }
    fn resolve(&mut self, strref: u32) -> Vec<u8> {
        self.parsed(strref)
    }
    fn set_custom_token(&mut self, table: TokenTable, slot: u32, text: &[u8]) {
        match table {
            TokenTable::Tlk => {
                self.tokens.insert(slot, String::from_utf8_lossy(text).into_owned());
            }
            TokenTable::SwTlk => {
                self.sw_tokens.insert(slot, text.to_vec());
            }
        }
    }
    fn object_name(&mut self, id: u32) -> Option<Vec<u8>> {
        let object = self.client_object(id);
        let strref = match &object {
            Some(ClientObject::Placeable { appearance, .. }) => {
                let a = *appearance;
                self.tables.get(self.res, "placeables").map_or(0, |t| t.int_entry(a, b"StrRef").0.unwrap_or(0))
            }
            _ => 0,
        };
        feedback::object_name(&One { object, strref, res: self.res }, id)
    }
    fn spell(&mut self, spell: i32) -> bool {
        self.tables.get(self.res, "spells").is_some_and(|t| spell >= 0 && spell < t.rows())
    }
    fn spell_name_text(&mut self, spell: i32) -> Vec<u8> {
        let strref = self.tables.get(self.res, "spells").map_or(0, |t| t.int_entry(spell, b"name").0.unwrap_or(0));
        self.res.talk(strref as u32)
    }
    fn door(&mut self, id: u32) -> Option<Door> {
        match self.runner.server.area.as_ref()?.objects.get(&ObjectId(id))? {
            Thing::Door(d) => Some(Door { door_type: d.appearance, generic_type: d.generic_type, position: d.object.position() }),
            _ => None,
        }
    }
    fn placeable(&mut self, id: u32) -> Option<Placeable> {
        match self.runner.server.area.as_ref()?.objects.get(&ObjectId(id))? {
            Thing::Placeable(p) => Some(Placeable { appearance: p.appearance as i32, position: p.object.position() }),
            _ => None,
        }
    }
    fn two_da_int(&mut self, column: Column, row: i32) -> i32 {
        let (table, name) = self.table(column);
        self.tables.get(self.res, table).map_or(0, |t| t.int_entry(row, name.as_bytes()).0.unwrap_or(0))
    }
    fn two_da_string(&mut self, column: Column, row: i32) -> Vec<u8> {
        let (table, name) = self.table(column);
        self.tables
            .get(self.res, table)
            .and_then(|t| {
                let c = t.column_index(name.as_bytes());
                t.cell_text(row, c).map(<[u8]>::to_vec)
            })
            .unwrap_or_default()
    }
    fn play_one_shot(&mut self, sound: &OneShot) {
        let name = String::from_utf8_lossy(&sound.resref).trim_end_matches('\0').to_string();
        let [x, y, z] = sound.position;
        let played = crate::ui_audio::with(|a| a.one_shot_3d(&name, [x, y, z + sound.height], sound.kind));
        println!("ui: feedback sound {name} at {:?} (+{} up, group {:#x}): {}", sound.position, sound.height, sound.kind, played.map_or("no sound (no --sound)".to_string(), |ms| format!("{ms} ms")));
    }
    fn set_feedback_info(&mut self, object: FeedbackObject, id: u32, text: &[u8]) {
        set_feedback_info(id, text);
        println!(
            "ui: feedback info over the {object:?} {id:#x}: {} for {FEEDBACK_INFO_MS} ms",
            String::from_utf8_lossy(text)
        );
    }
    fn show(&mut self, buffer: Buffer, text: &[u8], channel: u32, flag: u8) {
        // The buffer keeps the text raw ( and AppendToMsgBuffer copy it as it comes: a creature's name still
        // holds its editor note, "Sith Assault Trooper{boarder}"); the lists read it back through and
        // which run ParseStr over a text holding '<' or '{' (the note is dropped) and cut its trailing
        // spaces. The log line prints what the lists show.
        let mut player = self.player.clone();
        player.custom.extend(self.tokens.iter().map(|(k, v)| (*k, v.clone())));
        let table = crate::gui_dialog::token_table(self.res);
        let talk = |s: u32| self.res.talk(s);
        let shown = listed(text, &player, &table, &talk);
        println!("ui: feedback ({}): {}", if buffer == Buffer::Combat { "combat" } else { "feedback" }, String::from_utf8_lossy(&shown));
        crate::gui_screens::session_append(buffer, feedback::Line { text: text.to_vec(), channel, flag });
    }
}

/// The text of a feedback or combat buffer entry as the messages screen's lists show it ( and
/// `feedback::log_text`): ParseStr with the player character and the custom tokens set so far.
fn listed(text: &[u8], player: &Player, table: &crate::gui_dialog::TokenTable, talk: &dyn Fn(u32) -> Vec<u8>) -> Vec<u8> {
    feedback::log_text(text, |t| crate::gui_dialog::substitute(t, &mut crate::gui_dialog::StandaloneTokens { player, table, tlk: talk }))
}

fn kill_message(host: &mut Host<'_>, recipient: u32, creature: u32, xp: i32) {
    use tsl_net::client::cc_text::{CcStep, Reg, Src, TokenText, run, steps};
    use tsl_net::client::feedback::ClientFeedback;
    use tsl_net::ids::ClientId;
    let m = ClientFeedback::K04 { objects: [ClientId(tsl_combat::client_id(creature)), ClientId(tsl_combat::client_id(recipient))], value: xp as u32 };
    let Some(steps) = steps(&m) else { return };
    let (mut message, mut shown) = (Vec::new(), Vec::new());
    let host = std::cell::RefCell::new(host);
    run(&steps, &mut |_| false, &mut |step| {
        let mut host = host.borrow_mut();
        match step {
            CcStep::Token { slot, text } => {
                let text = match *text {
                    TokenText::Number(n) => n.to_string().into_bytes(),
                    TokenText::ObjectName(id) => host.object_name(id).unwrap_or_else(|| host.gui_string(tsl_net::client::cc_text::UNKNOWN_OBJECT_GUI)),
                    other => {
                        println!("ui: kill experience message: token {other:?} not shown");
                        Vec::new()
                    }
                };
                host.tokens.insert(*slot, String::from_utf8_lossy(&text).into_owned());
            }
            CcStep::Set { dst: Reg::Message, src: Src::Resolved(strref) } => message = host.parsed(*strref),
            CcStep::Show { channel, flag } => shown.push((std::mem::take(&mut message), *channel, *flag as u8)),
            other => println!("ui: kill experience message: step {other:?} not shown"),
        }
    });
    let host = host.into_inner();
    for (text, channel, flag) in shown {
        host.show(Buffer::Combat, &text, channel, flag);
    }
}

/// CC kind 0x13, trap/mine detected: runs `cc_text::steps` for `ClientFeedback::K13`
/// and appends the mine-detected feedback message.
fn trap_detected_message(host: &mut Host<'_>, creature: u32, trigger: u32, roll: i32, rank: i32, dc: i32) {
    use tsl_net::client::cc_text::{CcStep, Reg, Src, TokenText, run, steps};
    use tsl_net::client::feedback::ClientFeedback;
    use tsl_net::ids::ClientId;
    let m = ClientFeedback::K13 {
        objects: [ClientId(tsl_combat::client_id(creature)), ClientId(tsl_combat::client_id(trigger))],
        words: [roll.clamp(0, u16::MAX as i32) as u16, rank.clamp(0, u16::MAX as i32) as u16, dc.clamp(0, u16::MAX as i32) as u16],
    };
    let Some(steps) = steps(&m) else { return };
    let (mut message, mut shown) = (Vec::new(), Vec::new());
    let host = std::cell::RefCell::new(host);
    run(&steps, &mut |_| false, &mut |step| {
        let mut host = host.borrow_mut();
        match step {
            CcStep::Token { slot, text } => {
                let text = match *text {
                    TokenText::Number(n) => n.to_string().into_bytes(),
                    TokenText::ObjectName(id) => host.object_name(id).unwrap_or_else(|| host.gui_string(tsl_net::client::cc_text::UNKNOWN_OBJECT_GUI)),
                    _ => Vec::new(),
                };
                host.tokens.insert(*slot, String::from_utf8_lossy(&text).into_owned());
            }
            CcStep::Set { dst: Reg::Message, src: Src::Resolved(strref) } => message = host.parsed(*strref),
            CcStep::Show { channel, flag } => shown.push((std::mem::take(&mut message), *channel, *flag as u8)),
            _ => {}
        }
    });
    let host = host.into_inner();
    for (text, channel, flag) in shown {
        host.show(Buffer::Feedback, &text, channel, flag);
    }
}

/// CC kind 9, skill check result: runs `cc_text::steps` for `ClientFeedback::K09`
/// to append the roll breakdown to the Feedback Log (`0x580`) and show `"<Skill> *Failed*"` /
/// `"*Impossible*"` / `"*Key Required*"` over the target (`SetFeedbackInfo`, 5 s).
fn skill_data_message(host: &mut Host<'_>, objects: &[u32], integers: &[Option<i32>]) {
    use tsl_net::client::cc_text::{CcStep, Cond, FormatArg, Reg, Src, TokenText, run, steps};
    use tsl_net::client::feedback::ClientFeedback;
    use tsl_net::ids::ClientId;
    let inv = tsl_nwscript::commands::INVALID;
    let obj_a = objects.first().copied().unwrap_or(inv);
    let obj_b = objects.get(1).copied().unwrap_or(inv);
    let int = |i: usize| integers.get(i).copied().flatten().unwrap_or(0);
    let m = ClientFeedback::K09 {
        objects: [ClientId(tsl_combat::client_id(obj_a)), ClientId(tsl_combat::client_id(obj_b))],
        value: int(0) as u32,
        bytes: [int(1) as u8, int(2) as i8 as u8, int(3) as u8],
        flag: int(4) as u8,
        byte: int(5) as u8,
        last: int(6) as u32,
    };
    let Some(steps) = steps(&m) else { return };
    let reg_slot = |r: Reg| -> usize { r as usize };
    let regs = std::cell::RefCell::new(vec![Vec::<u8>::new(); tsl_net::client::cc_text::REGS]);
    let appended = std::cell::RefCell::new(Vec::<(Vec<u8>, u32, u8)>::new());
    let popups = std::cell::RefCell::new(Vec::<(u32, Vec<u8>)>::new());
    let host = std::cell::RefCell::new(host);
    let format_bytes = |fmt: &str, args: &[FormatArg], regs: &[Vec<u8>]| -> Vec<u8> {
        let mut out = Vec::new();
        let bytes = fmt.as_bytes();
        let mut i = 0;
        let mut arg_i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' && i + 1 < bytes.len() {
                match bytes[i + 1] {
                    b's' => {
                        if let Some(FormatArg::Text(r)) = args.get(arg_i) {
                            out.extend_from_slice(&regs[reg_slot(*r)]);
                        }
                        arg_i += 1;
                        i += 2;
                        continue;
                    }
                    b'd' => {
                        if let Some(FormatArg::Int(n)) = args.get(arg_i) {
                            out.extend_from_slice(n.to_string().as_bytes());
                        }
                        arg_i += 1;
                        i += 2;
                        continue;
                    }
                    b'%' => {
                        out.push(b'%');
                        i += 2;
                        continue;
                    }
                    _ => {}
                }
            }
            out.push(bytes[i]);
            i += 1;
        }
        out
    };
    run(
        &steps,
        &mut |cond| match cond {
            Cond::ObjectFound(id) => *id != inv && (*id & 0x7fff_ffff) != inv && host.borrow_mut().client_object(*id).is_some(),
            Cond::LongerThan { reg, len } => regs.borrow()[reg_slot(*reg)].len() > *len as usize,
            _ => false,
        },
        &mut |step| {
            let mut host = host.borrow_mut();
            let mut regs = regs.borrow_mut();
            match step {
                CcStep::Token { slot, text } => {
                    let bytes = match *text {
                        TokenText::Number(n) => n.to_string().into_bytes(),
                        TokenText::Gui(s) => host.gui_string(s),
                        TokenText::Resolved(s) => host.parsed(s),
                        TokenText::Reg(r) => regs[reg_slot(r)].clone(),
                        TokenText::Empty => Vec::new(),
                        TokenText::ObjectName(id) => host.object_name(id).unwrap_or_else(|| host.gui_string(tsl_net::client::cc_text::UNKNOWN_OBJECT_GUI)),
                        _ => Vec::new(),
                    };
                    host.tokens.insert(*slot, String::from_utf8_lossy(&bytes).into_owned());
                }
                CcStep::Set { dst, src } => {
                    let bytes = match src {
                        Src::Resolved(s) => host.parsed(*s),
                        Src::Number(n) => n.to_string().into_bytes(),
                        Src::Literal(lit) => lit.as_bytes().to_vec(),
                        Src::Reg(r) => regs[reg_slot(*r)].clone(),
                        Src::Gui(s) => host.gui_string(*s),
                        Src::Tlk(s) => host.res.talk(*s),
                        Src::Bytes(b) => b.clone(),
                        _ => Vec::new(),
                    };
                    regs[reg_slot(*dst)] = bytes;
                }
                CcStep::FormatText { dst, text, args } => {
                    let formatted = format_bytes(text, args, &regs);
                    regs[reg_slot(*dst)] = formatted;
                }
                CcStep::Append { channel, flag } => {
                    appended.borrow_mut().push((regs[reg_slot(Reg::Message)].clone(), *channel, *flag as u8));
                }
                CcStep::FeedbackInfo { id, reg } => {
                    popups.borrow_mut().push((*id & 0x7fff_ffff, regs[reg_slot(*reg)].clone()));
                }
                _ => {}
            }
        },
    );
    let host = host.into_inner();
    for (text, channel, flag) in appended.into_inner() {
        host.show(Buffer::Feedback, &text, channel, flag);
    }
    for (target_id, text) in popups.into_inner() {
        set_feedback_info(target_id, &text);
        println!(
            "ui: skill feedback info over {target_id:#x}: {} for {FEEDBACK_INFO_MS} ms (CC kind 9 -> SetFeedbackInfo 0x7f2200)",
            String::from_utf8_lossy(&text)
        );
    }
}

/// CC kind 7, saving throw result: runs `cc_text::steps` for `ClientFeedback::K07`
/// and appends the formatted saving throw breakdown to the Combat Log.
#[allow(clippy::too_many_arguments)]
fn save_roll_message(host: &mut Host<'_>, creature: u32, save: u8, kind: u8, roll: u8, bonus: i8, base: i8, dc: u8) {
    use tsl_net::client::cc_text::{CcStep, Reg, Src, TokenText, run, steps};
    use tsl_net::client::feedback::ClientFeedback;
    use tsl_net::ids::ClientId;
    let m = ClientFeedback::K07 {
        bytes: [save, kind, roll, bonus as u8, base as u8, dc],
        object: ClientId(tsl_combat::client_id(creature)),
    };
    let Some(steps) = steps(&m) else { return };
    let mut regs = vec![Vec::<u8>::new(); tsl_net::client::cc_text::REGS];
    let mut shown = Vec::new();
    let host = std::cell::RefCell::new(host);
    run(&steps, &mut |_| false, &mut |step| {
        let mut host = host.borrow_mut();
        match step {
            CcStep::Token { slot, text } => {
                let bytes = match *text {
                    TokenText::Number(n) => n.to_string().into_bytes(),
                    TokenText::Gui(s) => host.gui_string(s),
                    TokenText::Resolved(s) => host.parsed(s),
                    TokenText::Reg(r) => regs[r as usize].clone(),
                    TokenText::Empty => Vec::new(),
                    TokenText::ObjectName(id) => host.object_name(id).unwrap_or_else(|| host.gui_string(tsl_net::client::cc_text::UNKNOWN_OBJECT_GUI)),
                    _ => Vec::new(),
                };
                host.tokens.insert(*slot, String::from_utf8_lossy(&bytes).into_owned());
            }
            CcStep::Set { dst, src } => {
                let bytes = match src {
                    Src::Resolved(s) => host.parsed(*s),
                    Src::Number(n) => n.to_string().into_bytes(),
                    Src::Literal(lit) => lit.as_bytes().to_vec(),
                    Src::Reg(r) => regs[*r as usize].clone(),
                    Src::Gui(s) => host.gui_string(*s),
                    _ => Vec::new(),
                };
                regs[*dst as usize] = bytes;
            }
            CcStep::Add { dst, src } => {
                let bytes = match src {
                    Src::Resolved(s) => host.parsed(*s),
                    Src::Number(n) => n.to_string().into_bytes(),
                    Src::Literal(lit) => lit.as_bytes().to_vec(),
                    Src::Reg(r) => regs[*r as usize].clone(),
                    Src::Gui(s) => host.gui_string(*s),
                    _ => Vec::new(),
                };
                regs[*dst as usize].extend_from_slice(&bytes);
            }
            CcStep::Show { channel, flag } => {
                shown.push((std::mem::take(&mut regs[Reg::Message as usize]), *channel, *flag as u8));
            }
            _ => {}
        }
    });
    let host = host.into_inner();
    for (text, channel, flag) in shown {
        host.show(Buffer::Combat, &text, channel, flag);
    }
}

/// answers: the client options' Floating Numbers bit, the talk table, and the notes it gives.
struct Notes<'a> {
    numbers: bool,
    res: &'a ResHost,
    notes: Vec<Note>,
}

impl NoteHost for Notes<'_> {
    fn floating_numbers(&mut self) -> Option<bool> {
        Some(self.numbers)
    }
    fn gui_string(&mut self, number: u32) -> Vec<u8> {
        self.res.talk(number)
    }
    fn add(&mut self, note: Note) {
        self.notes.push(note);
    }
}

/// What one frame shows of a note's object: its scene instance's reticle point (GUI pixels), its model's position and
/// the camera's projection of it (0 to 1).
pub type View<'a> = dyn Fn(u32) -> Option<ObjectView> + 'a;

/// An object's view this frame: the scene instance the simulation's object is (None: the client has no object for it),
/// GetReticlePoint's node through the camera, the instance's position and its projection over the GUI's size.
pub fn object_view(scene: &tsl_render::scene::Scene, sim: &crate::playsim::PlaySim, camera: &tsl_render::camera::Camera, gui: (u32, u32), fb: (u32, u32), id: u32) -> Option<ObjectView> {
    use crate::hud_frame::{camera_point, module_camera, reticle};
    use tsl_render::hud_rules::Projected;
    let instance = sim.instance_of_object(id)?;
    let inst = scene.instances.get(instance)?;
    let model = inst.base.w_axis.truncate();
    let camera = module_camera(camera);
    let at = |p: Projected| match p {
        Projected::Front(x, y) | Projected::Behind(x, y) => Some([x, y]),
        Projected::Nothing => None,
    };
    let reticle = at(reticle(scene, &camera, gui, fb, instance)).map_or([0.0; 3], |[x, y]| [x, y, 0.0]);
    let projected = at(camera_point(&camera, gui, fb, model)).map_or([0.0; 2], |[x, y]| [x / gui.0 as f32, y / gui.1 as f32]);
    Some(ObjectView { reticle, in_scene: true, model: model.to_array(), projected })
}

/// The module camera as the floating texts' Update reads it (zdir: back along the view).
pub fn camera_view(camera: &tsl_render::camera::Camera, gui: (u32, u32)) -> CameraView {
    CameraView { zdir: (-camera.forward()).to_array(), position: camera.position.to_array(), gui: (gui.0 as i16, gui.1 as i16) }
}

impl Session {
    /// Non-destructively scans a slice of simulation `(kind, value)` `summary_events` and routes
    /// Light Side (Blue), Dark Side (Red), and Undivided (Purple, kind `6`) gains into
    /// [`Session::alignment_toasts`] AND the live HUD toast bridge (`redeemed_hud.rs`).
    /// Prevents balanced Undivided characters (`undivided_tier > 0`) from flashing Light Side blue
    /// when a frame's alignment events balance out to net zero (equal Light and Dark shifts in the
    /// same batch collapse cleanly to Purple). Returns how many alignment toasts were queued.
    pub fn observe_summary_events(&mut self, events: &[(u8, u32)], undivided_tier: u8) -> usize {
        if events.len() < self.seen_summary_events {
            // `play_ui::flush_summary` drained `runner.server.summary_events` on a prior frame.
            self.seen_summary_events = 0;
        }
        let slice = &events[self.seen_summary_events..];
        let mut light_sum: u16 = 0;
        let mut dark_sum: u16 = 0;
        let mut decoded: Vec<(feedback::AlignmentGainKind, u8)> = Vec::new();
        for &(kind, value) in slice {
            if let Some((align_kind, pts)) = feedback::AlignmentGainKind::from_summary_event(kind, value) {
                match align_kind {
                    feedback::AlignmentGainKind::Light => light_sum = light_sum.saturating_add(u16::from(pts)),
                    feedback::AlignmentGainKind::Dark => dark_sum = dark_sum.saturating_add(u16::from(pts)),
                    feedback::AlignmentGainKind::Purple => {}
                }
                decoded.push((align_kind, pts));
            }
        }
        let balanced_cancel = undivided_tier > 0 && light_sum > 0 && light_sum == dark_sum;
        let mut added = 0usize;
        if balanced_cancel {
            // Emit explicit Purple events plus one unified Purple balance toast instead of flashing Light blue.
            for (align_kind, pts) in decoded.iter().copied().filter(|(k, _)| *k == feedback::AlignmentGainKind::Purple) {
                self.alignment_toasts.push(align_kind, pts, None);
                enqueue_hud_alignment_toast(feedback::AlignmentGainToast::new(align_kind, pts, None));
                added += 1;
            }
            if added == 0 {
                let pts = light_sum.min(u16::from(u8::MAX)) as u8;
                self.alignment_toasts.push(feedback::AlignmentGainKind::Purple, pts, Some("Sovereign Balance"));
                enqueue_hud_alignment_toast(feedback::AlignmentGainToast::new(
                    feedback::AlignmentGainKind::Purple,
                    pts,
                    Some("Sovereign Balance"),
                ));
                added = 1;
            }
        } else {
            for (align_kind, pts) in decoded {
                self.alignment_toasts.push(align_kind, pts, None);
                enqueue_hud_alignment_toast(feedback::AlignmentGainToast::new(align_kind, pts, None));
                println!(
                    "ui: alignment toast queued: {} (+{}, icon={})",
                    align_kind.headline(),
                    pts,
                    align_kind.icon_png_file()
                );
                added += 1;
            }
        }
        self.seen_summary_events = events.len();
        added
    }

    /// The simulation's records for the client since the last frame: the party's feedback messages through
    /// AddFeedbackMessage into the session's buffers, and the combat's notes through the floating note ( and
    /// `numbers`: the Floating Numbers option), returned for [`Session::float`].
    pub fn take(&mut self, runner: &mut Runner, w: &mut MemWorld<ResHost>, player: &Player, pc: u32, numbers: bool) -> Vec<Note> {
        let und_tier = tsl_sim::undivided::undivided_tier(&runner.server, pc);
        set_hud_undivided_tier(und_tier);
        let summary_snapshot = runner.server.summary_events.clone();
        self.observe_summary_events(&summary_snapshot, und_tier);
        let calls: Vec<tsl_sim::party_world::Call> = runner.server.party.calls.get(self.calls..).map(<[_]>::to_vec).unwrap_or_default();
        self.calls = runner.server.party.calls.len();
        let mut absorbed_targets: Vec<u32> = Vec::new();
        for call in calls {
            match call {
                tsl_sim::party_world::Call::Feedback { message, integer, .. } => {
                    let data = MessageData { ints: integer.into_iter().collect(), ..Default::default() };
                    let mut host = Host { runner, res: &mut w.host, tables: &mut self.tables, player, tokens: &mut self.tokens, sw_tokens: &mut self.sw_tokens, pc };
                    feedback::add_feedback_message(&mut host, message as u16, Some(&data), b"");
                }
                tsl_sim::party_world::Call::KillMessage { recipient, creature, xp } => {
                    let mut host = Host { runner, res: &mut w.host, tables: &mut self.tables, player, tokens: &mut self.tokens, sw_tokens: &mut self.sw_tokens, pc };
                    kill_message(&mut host, recipient, creature, xp);
                }
                // A mine's blast attempt on a door: the custom tokens 1 to 6 (the
                // GUI string 0x1f616 or 0x1f615, the total, "20", the rank, the mine's strength, the lock's DC), then GUI string
                // 0x1f617 with them appended to the feedback buffer (AppendToMsgBuffer(line, 0x80, 0)).
                tsl_sim::party_world::Call::BlastMessage { success, total, rank, roll, dc } => {
                    let mut host = Host { runner, res: &mut w.host, tables: &mut self.tables, player, tokens: &mut self.tokens, sw_tokens: &mut self.sw_tokens, pc };
                    let result = host.parsed(if success { 0x1f616 } else { 0x1f615 });
                    for (slot, text) in [(1, String::from_utf8_lossy(&result).into_owned()), (2, total.to_string()), (3, "20".to_string()), (4, rank.to_string()), (5, roll.to_string()), (6, dc.to_string())] {
                        host.tokens.insert(slot, text);
                    }
                    let line = host.parsed(0x1f617);
                    host.show(Buffer::Feedback, &line, 0x80, 0);
                }
                // One line a kill's experience decided, with its inputs (tsl-sim's kill_xp.rs).
                tsl_sim::party_world::Call::Kill { line, .. } => println!("ui: {line}"),
                // An action handler's SendFeedbackMessage: the message data's object 0 when there is one (the
                // use's 0xd names the locked placeable: case 0xd plays its locked sound and shows string 0x59d).
                tsl_sim::party_world::Call::ObjectFeedback { message, object, .. } => {
                    let data = MessageData { objects: object.into_iter().collect(), ..Default::default() };
                    let mut host = Host { runner, res: &mut w.host, tables: &mut self.tables, player, tokens: &mut self.tokens, sw_tokens: &mut self.sw_tokens, pc };
                    feedback::add_feedback_message(&mut host, message as u16, Some(&data), b"");
                }
                // Awareness trap/mine detection.
                tsl_sim::party_world::Call::TrapDetected { creature, trigger, roll, rank, dc } => {
                    let mut host = Host { runner, res: &mut w.host, tables: &mut self.tables, player, tokens: &mut self.tokens, sw_tokens: &mut self.sw_tokens, pc };
                    trap_detected_message(&mut host, creature, trigger, roll, rank, dc);
                }
                // Skill check result.
                tsl_sim::party_world::Call::SkillData { objects, integers, .. } => {
                    let mut host = Host { runner, res: &mut w.host, tables: &mut self.tables, player, tokens: &mut self.tokens, sw_tokens: &mut self.sw_tokens, pc };
                    skill_data_message(&mut host, &objects, &integers);
                }
                // Combat/effect feedback (`0x3e` immunity, `0x3f`/`0x42` damage resistance & shields,
                // `0x40`/`0x43` damage reduction, `0x44` spell immunity, `0x8e` on-hit, etc.).
                tsl_sim::party_world::Call::CombatFeedback { message, objects, integers, floats } => {
                    if matches!(message, 0x3e | 0x3f | 0x40 | 0x42 | 0x43)
                        && let Some(&target) = objects.first()
                    {
                        let key = target & 0x7fff_ffff;
                        if !absorbed_targets.contains(&key) {
                            absorbed_targets.push(key);
                        }
                    }
                    let data = MessageData { ints: integers, floats, strings: Vec::new(), objects };
                    let mut host = Host { runner, res: &mut w.host, tables: &mut self.tables, player, tokens: &mut self.tokens, sw_tokens: &mut self.sw_tokens, pc };
                    feedback::add_feedback_message(&mut host, message, Some(&data), b"");
                }
                // Saving throw roll (`saves.rs` -> CC kind 7, `ClientFeedback::K07`).
                tsl_sim::party_world::Call::SaveRoll { creature, save, kind, roll, bonus, base, dc } => {
                    let mut host = Host { runner, res: &mut w.host, tables: &mut self.tables, player, tokens: &mut self.tokens, sw_tokens: &mut self.sw_tokens, pc };
                    save_roll_message(&mut host, creature, save, kind, roll, bonus, base, dc);
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        let mut damaged_targets: Vec<u32> = Vec::new();
        for (object, kind, value) in std::mem::take(&mut runner.server.client_notes) {
            if kind == 0 {
                damaged_targets.push(object & 0x7fff_ffff);
            }
            let mut notes = Notes { numbers, res: &w.host, notes: Vec::new() };
            floaty::client_note(&mut notes, object, kind, value);
            out.extend(notes.notes);
        }
        // When a shield/resistance/immunity completely absorbs an attack (no HP damage note over
        // that target this frame), float "Absorbed" so the hit visibly registers on screen too.
        if numbers {
            for target in absorbed_targets {
                if !damaged_targets.contains(&target) {
                    out.push(Note {
                        object: tsl_combat::client_id(target),
                        text: b"Absorbed".to_vec(),
                        color: [0.70, 0.90, 1.0],
                        duration: floaty::SHORT,
                    });
                }
            }
        }
        out
    }

    /// Resets the per-frame `summary_events` observation watermark once `play_ui::flush_summary`
    /// has drained `runner.server.summary_events` for the current frame, so consecutive 1-event
    /// frames are never dropped.
    pub fn reset_summary_frame(&mut self) {
        self.seen_summary_events = 0;
    }

    /// The HUD's list this frame: the new notes added, then every text's
    /// Update, the ones that ran out taken out.
    pub fn float(&mut self, w: &mut MemWorld<ResHost>, notes: &[Note], view: &View, camera: Option<&CameraView>, dt: f32) {
        self.reset_summary_frame();
        self.alignment_toasts.step(dt);
        let gui = crate::gui_hud::gui_size(w).map(|(x, y)| (x as i16, y as i16)).unwrap_or((640, 480));
        for n in notes {
            if let Err(e) = self.add(w, n, view(n.object & 0x7fff_ffff).as_ref(), gui) {
                eprintln!("ui: floating text: {e}");
            }
            println!("ui: floating text over {:#x}: {} ({} s)", n.object, String::from_utf8_lossy(&n.text), n.duration);
        }
        if let Some(camera) = camera {
            let gone = self.floaties.update(dt, &|id| view(id & 0x7fff_ffff), camera);
            self.spare.extend(gone.into_iter().map(|f| f.handle));
        }
    }

    /// and label: the text params set as the set-up sets them (alignment 0x12, the text, the
    /// colour, alpha 1, fnt_d16x16), its line height read back for the extent.
    fn add(&mut self, w: &mut MemWorld<ResHost>, note: &Note, object: Option<&ObjectView>, gui: (i16, i16)) -> Res<()> {
        let label = match self.spare.pop() {
            Some(l) => l,
            None => w.new_control(Class::Label)?,
        };
        let params = text_params(Class::Label, label);
        w.tcall(tsl_gui::funcs::draw::F_TEXT_SET_ALIGNMENT, params, &[floaty::ALIGNMENT])?;
        gui_menu::set_text_at(w, params, &note.text)?;
        gui_menu::set_color_at(w, params, note.color)?;
        w.wf32(params + tsl_gui::obj::text::P_ALPHA, 1.0)?;
        let font = w.scratch(16)?;
        w.write(font, &tsl_gui::funcs::draw::resref_of(floaty::FONT.as_bytes()))?;
        w.tcall(tsl_gui::funcs::draw::F_TEXT_SET_BASE_FONT, params, &[font])?;
        w.reset_scratch();
        let line = w.tcall(tsl_gui::funcs::draw::F_TEXT_LINE_HEIGHT, label + LABEL_TEXT, &[])? as i32;
        let dropped = self.floaties.add(note, object, gui, line, label);
        self.spare.extend(dropped.into_iter().map(|f| f.handle));
        Ok(())
    }

    /// virtual method's floating texts: AurGUIStartLayer, then a viewport over the HUD's panel (its extent
    /// colour and alpha ), newest first, each as CSWGuiBlackenedLabel::Draw draws it.
    pub fn draw(&self, w: &mut MemWorld<ResHost>, panel: u32) -> Res<()> {
        if self.floaties.texts.is_empty() {
            return Ok(());
        }
        let e: Vec<u32> = (0..4).map(|i| w.r32(panel + 4 + 4 * i)).collect::<Res<_>>()?;
        let alpha = w.r32(panel + 0x50)?;
        w.ccall(tsl_gui::funcs::panel::AUR_START_LAYER, &[])?;
        if w.ccall(AUR_OPEN_VIEWPORT, &[e[0], e[1], e[2], e[3], panel + 0x54, 0, alpha])? == 0 {
            return Ok(());
        }
        for f in self.floaties.texts.iter().rev() {
            if let Err(e) = blackened(w, f) {
                eprintln!("ui: floating text draw: {e}");
            }
        }
        w.ccall(AUR_CLOSE_VIEWPORT, &[])?;
        w.reset_scratch();
        Ok(())
    }
}

fn put_extent(w: &mut MemWorld<ResHost>, e: [i32; 4]) -> Res<u32> {
    let at = w.scratch(16)?;
    for (i, v) in e.iter().enumerate() {
        w.wi32(at + 4 * i as u32, *v)?;
    }
    Ok(at)
}

/// One text: the model's extent, visible bit and alpha on its label, then CSWGuiBlackenedLabel::Draw: the text's extent
/// moved (-1, +1), (+2, 0), (0, -2), (-2, 0) with the colour black, drawn each time, then its own colour
/// the extent back and CSWGuiLabel::Draw (its border and text).
fn blackened(w: &mut MemWorld<ResHost>, f: &Floaty) -> Res<()> {
    let label = f.handle;
    let at = put_extent(w, f.extent)?;
    w.vcall(label, V_SET_EXTENT, &[at])?;
    w.reset_scratch();
    w.wbits(label + control::FLAGS, control::VISIBLE, if f.visible { control::VISIBLE } else { 0 })?;
    let params = text_params(Class::Label, label);
    w.wf32(params + tsl_gui::obj::text::P_ALPHA, f.alpha)?;
    // Nothing on the way reads the visible bit (virtual method calls Draw for every text, and neither the blackened label's
    // Draw, CSWGuiLabel::Draw nor CSWGuiText's tests it): a text whose object went behind the camera stays where it
    // was last placed.
    let text = label + LABEL_TEXT;
    let mut e = [0i32; 4];
    for (i, v) in e.iter_mut().enumerate() {
        *v = w.ri32(text + TEXT_EXTENT + 4 * i as u32)?;
    }
    let colour = [w.rf32(text + TEXT_COLOR)?, w.rf32(text + TEXT_COLOR + 4)?, w.rf32(text + TEXT_COLOR + 8)?];
    gui_menu::set_color_at(w, params, [0.0; 3])?;
    let dt = 1f32.to_bits();
    e[0] -= 1;
    e[1] += 1;
    for step in [None, Some((2, 0)), Some((0, -2)), Some((-2, 0))] {
        if let Some((dx, dy)) = step {
            e[0] += dx;
            e[1] += dy;
        }
        let at = put_extent(w, e)?;
        w.vcall(text, V_SET_EXTENT, &[at])?;
        w.vcall(text, V_TEXT_DRAW, &[dt])?;
        w.reset_scratch();
    }
    gui_menu::set_color_at(w, params, colour)?;
    e[1] += 1;
    e[0] += 1;
    let at = put_extent(w, e)?;
    w.vcall(text, V_SET_EXTENT, &[at])?;
    w.reset_scratch();
    w.vcall(label, V_DRAW, &[dt])?;
    w.reset_scratch();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui_dialog::{StandaloneTokens, TokenTable, substitute};

    /// The kill's message (CC kind 4: string 0x57f with the creature's and the recipient's names and the amount in
    /// custom tokens) is built by a first ParseStr pass, which copies a token's text in as it is: the name of the
    /// boarders' troopers still holds its editor note "{boarder}" in the combat buffer ( keeps what it is
    /// given). The combat list reads the entry through, whose ParseStr (it copies up to a '{' and
    /// goes on after the '}') drops the note: the player reads "Sith Assault Trooper", and the log line must print that.
    /// The log printed the buffer's text, braces and all ("killed Sith Assault Trooper{boarder}: 100 XP").
    #[test]
    fn the_kill_line_the_lists_show_has_no_editor_note() {
        let mut player = Player::default();
        player.custom.insert(1, "Exile".into());
        player.custom.insert(2, "Sith Assault Trooper{boarder}".into());
        player.custom.insert(3, "100".into());
        let table = TokenTable::new();
        let talk = |_: u32| Vec::new();
        let template = b"<CUSTOM1> killed <CUSTOM2>: <CUSTOM3> XP";
        // The message as the buffer holds it.
        let stored = substitute(template, &mut StandaloneTokens { player: &player, table: &table, tlk: &talk });
        assert_eq!(stored, b"Exile killed Sith Assault Trooper{boarder}: 100 XP");
        // The message as the list shows it.
        assert_eq!(listed(&stored, &player, &table, &talk), b"Exile killed Sith Assault Trooper: 100 XP");
    }

    /// and parse only an entry holding a '<' or a '{', and only then cut its trailing spaces.
    #[test]
    fn a_plain_entry_is_listed_as_it_is() {
        let player = Player::default();
        let table = TokenTable::new();
        let talk = |_: u32| Vec::new();
        assert_eq!(listed(b"Mining Droid Mark I  ", &player, &table, &talk), b"Mining Droid Mark I  ");
        assert_eq!(listed(b"Mining Droid Mark I{Loot}  ", &player, &table, &talk), b"Mining Droid Mark I");
    }

    #[test]
    fn session_observes_light_dark_and_purple_summary_events_non_destructively() {
        let _ = take_hud_alignment_toasts();
        let mut session = Session::default();
        // Mix of XP (2), Light Side (4, +5), Dark Side (5, -10i8), and Purple Undivided (6, 2)
        let events = vec![
            (2u8, 500u32),
            (4u8, 5u32),
            (5u8, (-10i8) as u8 as u32),
            (6u8, 2u32),
        ];
        assert_eq!(session.observe_summary_events(&events, 0), 3);
        // Re-observing the same undrained slice must NOT duplicate toasts
        assert_eq!(session.observe_summary_events(&events, 0), 0);
        let active = session.alignment_toasts.active();
        assert_eq!(active.len(), 3);
        assert_eq!(active[0].kind, feedback::AlignmentGainKind::Light);
        assert_eq!(active[1].kind, feedback::AlignmentGainKind::Dark);
        assert_eq!(active[2].kind, feedback::AlignmentGainKind::Purple);
        assert_eq!(active[2].points, 2);

        // Live HUD bridge must receive all 3 toasts in order for `RedeemedUiRenderer::draw_playtest`
        let bridged = take_hud_alignment_toasts();
        assert_eq!(bridged.len(), 3);
        assert_eq!(bridged[0].kind, feedback::AlignmentGainKind::Light);
        assert_eq!(bridged[1].kind, feedback::AlignmentGainKind::Dark);
        assert_eq!(bridged[2].kind, feedback::AlignmentGainKind::Purple);

        // Once play_ui drains summary_events (empty slice), a new Purple event resets high-water cleanly
        assert_eq!(session.observe_summary_events(&[], 0), 0);
        let next = vec![(6u8, 1u32)];
        assert_eq!(session.observe_summary_events(&next, 0), 1);
        assert_eq!(take_hud_alignment_toasts().len(), 1);
    }

    #[test]
    fn session_does_not_drop_consecutive_single_event_frames() {
        let _ = take_hud_alignment_toasts();
        let mut session = Session::default();

        // Frame N: 1 alignment event observed in take(), then flush_summary drains summary_events,
        // then float() calls reset_summary_frame().
        assert_eq!(session.observe_summary_events(&[(6u8, 2u32)], 1), 1);
        assert_eq!(take_hud_alignment_toasts().len(), 1);
        session.reset_summary_frame();

        // Frame N+1: 1 new alignment event (same len == 1 as Frame N) must NOT be dropped!
        assert_eq!(session.observe_summary_events(&[(5u8, (-5i8) as u8 as u32)], 0), 1);
        let frame2 = take_hud_alignment_toasts();
        assert_eq!(frame2.len(), 1);
        assert_eq!(frame2[0].kind, feedback::AlignmentGainKind::Dark);
        assert_eq!(frame2[0].points, 5);
    }

    #[test]
    fn undivided_character_balanced_events_never_flash_light_side_blue() {
        let _ = take_hud_alignment_toasts();
        let mut session = Session::default();
        // Equal-and-opposite Light (+5) and Dark (-5) shifts on a Tier-1 Undivided character collapse to Purple!
        let events = vec![(4u8, 5u32), (5u8, (-5i8) as u8 as u32)];
        assert_eq!(session.observe_summary_events(&events, 1), 1);
        let toasts = take_hud_alignment_toasts();
        assert_eq!(toasts.len(), 1);
        assert_eq!(toasts[0].kind, feedback::AlignmentGainKind::Purple);
        assert_eq!(toasts[0].kind.icon_png_file(), "pr_align_purple.png");
    }
}
