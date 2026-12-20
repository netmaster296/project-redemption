//! The one-liners and barks on the simulation (tsl-dialogue's bark.rs; section
//! 3d): SpeakOneLinerConversation and BarkString as script routines, AIActionBarkString for the
//! action queue's BARK_STRING, the one-liner a conversation barks (from the
//! conversation's GetStartingEntry) and ClearAllPlayerHostileActions (UpdateDialog's).
//!
//! What the client would show goes to `Barks::said` for a viewer (redemption prints them): the
//! chat message's line (its text in English, the language byte's gender), the bark over an
//! object, the GUI's own bubble, the message log's line. What isn't modelled: the message
//! log's option, the GUI's fade and the bubble's position (noted, not
//! applied), the chat message's per-player range (the one player is told).

use std::rc::Rc;

use tsl_dialogue::bark::{self as lift, BarkWorld};
use tsl_dialogue::flow::{At, Call, Class, Field, Host, NodeAt, Nodes, Params, Player, Ret, Wait};
use tsl_dialogue::model::{Dlg, LocText, Res, res_empty, res_text};
use tsl_formats::ResType;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;
use tsl_world::loc::{Loc, NoTalk, Talk};
use tsl_world::talk::TalkTable;

use crate::dialogue::SimHost;
use crate::script::{Answer, Observer, Runner};

/// What the client was asked to show.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// SpeakOneLinerConversation's chat message (volume 8) from `speaker`: the line's text (the
    /// CExoLocString's English string for the language byte), its sound, the token target.
    OneLiner { speaker: u32, text: Vec<u8>, sound: String, target: u32, language: u8 },
    /// A bark over an object: the text and the sound.
    Bark { over: u32, text: Vec<u8>, sound: String },
    /// BarkString on OBJECT_INVALID: the GUI's own bubble.
    Bubble { text: Vec<u8>, sound: String },
    /// The bark's message-log line ("name: text").
    Log { line: Vec<u8> },
}

/// The barks the client was asked for, until a viewer takes them.
#[derive(Default)]
pub struct Barks {
    pub said: Vec<Said>,
    pub position: Option<(i32, i32)>,
}

impl Barks {
    pub fn take(&mut self) -> Vec<Said> {
        std::mem::take(&mut self.said)
    }
}

/// `BarkWorld` over the simulation: the install's talk table, the server's rand seed.
struct SimWorld {
    talk: Option<Rc<TalkTable>>,
    seed: u32,
    in_conversation: bool,
    area: Vec<u32>,
    party: Vec<u32>,
    reputations: Vec<(u32, i32)>,
}

impl SimWorld {
    fn new(runner: &mut Runner) -> SimWorld {
        let talk = crate::dialogue::talk_table(runner);
        let s = &runner.server;
        SimWorld { talk, seed: s.rand_seed, in_conversation: s.dialogue.gui_owner != 0, area: Vec::new(), party: Vec::new(), reputations: Vec::new() }
    }

    fn talk(&self) -> &dyn Talk {
        match &self.talk {
            Some(t) => &**t,
            None => &NoTalk,
        }
    }

    /// The rolls it made go back to the server.
    fn finish(self, runner: &mut Runner) {
        runner.server.rand_seed = self.seed;
    }
}

impl BarkWorld for SimWorld {
    fn loc(&mut self, text: Option<&LocText>) -> Loc {
        tsl_dialogue::text::loc(text, self.talk())
    }

    fn fetch(&mut self, strref: u32, alternate: u8) -> (Vec<u8>, Res) {
        let text = self.talk().fetch(strref, alternate);
        let sound = self.talk.as_ref().map_or([0; 16], |t| t.sound(strref, alternate));
        (text, sound)
    }

    fn rand(&mut self) -> i32 {
        let (next, value) = tsl_nwscript::commands::random::rand_step(self.seed);
        self.seed = next;
        value
    }

    fn gui_in_conversation(&mut self) -> bool {
        self.in_conversation
    }

    fn module_area_objects(&mut self) -> Vec<u32> {
        self.area.clone()
    }

    fn party_member(&mut self, id: u32) -> u32 {
        self.party.contains(&id) as u32
    }

    fn reputation(&mut self, id: u32, _: u32) -> i32 {
        self.reputations.iter().find(|r| r.0 == id).map_or(50, |r| r.1)
    }
}

/// The steps' host for the barks: tsl-sim's own (`SimHost`), with the barks' calls answered here.
struct BarkHost<'h, 'a> {
    inner: &'h mut SimHost<'a>,
}

impl BarkHost<'_, '_> {
    fn said(&mut self, s: Said) {
        self.inner.runner.server.barks.said.push(s);
    }

    /// A sound resref as text (empty for none).
    fn sound(r: &Res) -> String {
        res_text(r)
    }

    /// A CExoLocString's text for English (GetString(0, gender) on the copy, the talk table
    /// behind it).
    fn text(&mut self, mut loc: Loc, gender: u8) -> Vec<u8> {
        let talk = crate::dialogue::talk_table(self.inner.runner);
        let talk: &dyn Talk = match &talk {
            Some(t) => &**t,
            None => &NoTalk,
        };
        loc.get_string(0, gender, talk)
    }
}

macro_rules! forward {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty;)*) => {
        $(fn $name(&mut self, $($arg: $ty),*) -> $ret { self.inner.$name($($arg),*) })*
    };
}

impl Host for BarkHost<'_, '_> {
    forward! {
        get(f: Field) -> u32;
        set(f: Field, value: u32) -> ();
        players() -> Vec<Player>;
        clear_players() -> ();
        set_params(p: Params) -> ();
        object_id() -> u32;
        object_tag() -> Option<Vec<u8>>;
        is_creature() -> bool;
        object_class(id: u32) -> Class;
        as_object(id: u32) -> Option<u32>;
        area_objects(owner: u32) -> Option<Vec<u32>>;
        player_creature() -> u32;
        player_creature_of(player: u32) -> u32;
        client_id(id: u32) -> u32;
        animated_cut() -> bool;
        node_text(n: NodeAt, language: u8) -> Vec<u8>;
        party_member(slot: u32) -> u32;
        gui_lists_tag(tag: &[u8]) -> bool;
        client_object_ready(client: u32) -> bool;
        client_to_server(client: u32) -> u32;
        world_time() -> (u32, u32);
        add_times(a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)>;
        subtract_times(a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)>;
        compare_times(a: (u32, u32), b: (u32, u32)) -> i32;
        conversation_of(id: u32) -> u32;
        ignores_range(id: u32) -> bool;
        position(id: u32) -> Option<[f32; 3]>;
        area_of(id: u32) -> u32;
        speakers() -> Vec<(u32, Vec<u8>)>;
        clear_speakers() -> ();
        push_speaker(id: u32, tag: Vec<u8>) -> ();
        node_angle(entry: u32) -> u32;
        set_node_angle(entry: u32, angle: u32) -> ();
        second_angle(entry: u32) -> u32;
        set_second_angle(entry: u32, angle: u32) -> ();
        sound_exists(entry: u32) -> u8;
        append_sound(entry: u32, suffix: Vec<u8>) -> ();
        voice_over(entry: u32) -> bool;
        vo_disabled() -> u32;
        text_voice(n: NodeAt, language: u8) -> (f32, u32);
        reading_time(n: NodeAt, language: u8) -> f32;
        client_waits(what: Wait) -> u32;
        player_of(creature: u32) -> Option<(u32, u32)>;
        gender(creature: u32) -> Option<u8>;
        default_language() -> u8;
        own_conversation() -> Res;
        remove_first_player() -> ();
    }

    fn nearest_by_name(&mut self, from: u32, tag: &[u8], range: f32) -> u32 {
        self.inner.nearest_by_name(from, tag, range)
    }

    fn call(&mut self, c: Call, at: At) -> Ret {
        match c {
            Call::OneLinerChat { speaker, text, target, language, sound } => {
                let text = self.text(text, language);
                self.said(Said::OneLiner { speaker, text, sound: Self::sound(&sound), target, language });
                Ret::of(1)
            }
            Call::ClientBark { client, text, sound } => {
                let over = self.inner.client_to_server(client);
                self.said(Said::Bark { over, text, sound: Self::sound(&sound) });
                Ret::default()
            }
            Call::BarkBubble { text, sound } => {
                self.said(Said::Bubble { text, sound: Self::sound(&sound) });
                Ret::default()
            }
            Call::BarkLog { line } => {
                self.said(Said::Log { line });
                Ret::default()
            }
            Call::BarkPosition { x, y } => {
                self.inner.runner.server.barks.position = Some((x, y));
                Ret::default()
            }
            Call::BarkFade => {
                let crate::server::Server { cutscene, clock, .. } = &mut self.inner.runner.server;
                cutscene.take_world_fade(clock);
                Ret::default()
            }
            Call::ClearActions { obj } => {
                self.inner.runner.clear_all_actions(obj, true);
                Ret::default()
            }
            Call::ClientClearActions { .. } => Ret::default(),
            c => self.inner.call(c, at),
        }
    }
}

/// LoadDialog(gff, 0) on the DLG as the module's resources have it (SpeakOneLinerConversation's
/// load: no links). None: no such resource, or the load fails.
pub fn load_one_liner(runner: &Runner, resref: &str) -> Option<Dlg> {
    struct Voice {
        emotion: Option<tsl_formats::twoda::TwoDA>,
        alien: Option<tsl_formats::twoda::TwoDA>,
    }
    impl tsl_dialogue::AlienVoice for Voice {
        fn emotion_label(&mut self, emotion: i32) -> Option<Vec<u8>> {
            let v = self.emotion.as_ref()?.get(usize::try_from(emotion).ok()?, "LABEL")?;
            (!v.is_empty() && v != "****").then(|| v.as_bytes().to_vec())
        }
        fn voice(&mut self, race: i32, label: &[u8]) -> Option<Vec<u8>> {
            let v = self.alien.as_ref()?.get(usize::try_from(race).ok()?, std::str::from_utf8(label).ok()?)?;
            (!v.is_empty() && v != "****").then(|| v.as_bytes().to_vec())
        }
    }
    let resman = &runner.server.resman;
    let bytes = resman.read(resref, ResType(2029)).ok().flatten()?;
    let file = tsl_world::gff::File::new(&bytes)?;
    let table = |name: &str| resman.read(name, ResType(2017)).ok().flatten().and_then(|b| tsl_formats::twoda::TwoDA::parse(&b).ok());
    let mut voice = Voice { emotion: table("emotion"), alien: table("alienvo") };
    let d = Dlg::load(&file, &tsl_dialogue::res_from_text(resref.as_bytes()), false, &mut voice);
    d.ok.then_some(d)
}

/// SpeakOneLinerConversation(resref, target): for a caller that is
/// an object of the area (the handler's valid CSWSObject), on it.
pub fn speak_one_liner(runner: &mut Runner, observer: &mut dyn Observer, me: u32, resref: &[u8], target: u32) -> u32 {
    if runner.server.area.as_ref().and_then(|a| a.get(ObjectId(me))).is_none() {
        return 0;
    }
    let name = {
        let mut h = SimHost { runner: &mut *runner, observer: &mut *observer, obj: me, dialog: 0 };
        lift::one_liner_resref(&mut h, resref)
    };
    if res_empty(&name) {
        return 0;
    }
    let Some(d) = load_one_liner(runner, &res_text(&name)) else { return 0 };
    let mut w = SimWorld::new(runner);
    let spoke = {
        let mut inner = SimHost { runner: &mut *runner, observer: &mut *observer, obj: me, dialog: 0 };
        lift::speak_loaded(&mut BarkHost { inner: &mut inner }, &mut w, &d, target)
    };
    w.finish(runner);
    spoke
}

/// BarkString(object, strref, x, y) (routine 671) once popped.
pub fn bark_string(runner: &mut Runner, observer: &mut dyn Observer, me: u32, object: u32, strref: u32, x: i32, y: i32) {
    let mut w = SimWorld::new(runner);
    {
        let mut inner = SimHost { runner: &mut *runner, observer: &mut *observer, obj: me, dialog: 0 };
        lift::bark_string(&mut BarkHost { inner: &mut inner }, &mut w, object, strref, x, y);
    }
    w.finish(runner);
}

/// AIActionBarkString on `id` (the BARK_STRING action's strref): its answer, 2 (done).
pub fn action_bark(runner: &mut Runner, observer: &mut dyn Observer, id: u32, strref: u32) -> u32 {
    let mut w = SimWorld::new(runner);
    let r = {
        let mut inner = SimHost { runner: &mut *runner, observer: &mut *observer, obj: id, dialog: 0 };
        lift::action_bark_string(&mut BarkHost { inner: &mut inner }, &mut w, strref)
    };
    w.finish(runner);
    r
}

/// The one-liner bark on a conversation's step (`h` its owner's, `d` its DLG).
pub fn one_liner(h: &mut SimHost<'_>, d: &dyn Nodes, entry: u32) {
    let mut w = SimWorld::new(h.runner);
    lift::bark(&mut BarkHost { inner: h }, &mut w, d, entry);
    w.finish(h.runner);
}

/// ClearAllPlayerHostileActions on a conversation's step: the module's area's creatures, their
/// party flag and reputation towards the player's creature read first. Also drains queued combat
/// round actions on hostiles and non-PC party companions so active swings cannot injure or kill
/// participants mid-dialogue.
pub fn clear_hostile(h: &mut SimHost<'_>) {
    let mut w = SimWorld::new(h.runner);
    let pc = crate::dialogue::player_creature(h.runner);
    if let Some(area) = h.runner.server.area.as_ref() {
        w.area = area.list.iter().map(|id| id.0).collect();
        w.party = w.area.iter().copied().filter(|&id| area.creature(ObjectId(id)).is_some_and(|c| c.data.party_member != 0)).collect();
    }
    w.reputations = w.area.iter().map(|&id| (id, h.runner.reputation(id, pc).unwrap_or(50))).collect();
    let combatants: Vec<u32> = w
        .area
        .iter()
        .copied()
        .filter(|&id| {
            id != pc
                && (w.reputations.iter().find(|&&(i, _)| i == id).map_or(50, |&(_, r)| r) <= 10 || w.party.contains(&id))
                && crate::combat::in_combat(h.runner, id)
        })
        .collect();
    lift::clear_hostile(&mut BarkHost { inner: h }, &mut w);
    w.finish(h.runner);
    for id in combatants {
        h.runner.app_clear_all_actions(id);
    }
}

/// A line for a viewer's log.
pub fn describe(s: &Said) -> String {
    let text = |t: &[u8]| tsl_dialogue::text::display(t);
    match s {
        Said::OneLiner { speaker, text: t, sound, target, .. } => format!("one-liner from {speaker:#x} (to {target:#x}): {:?} [{sound}]", text(t)),
        Said::Bark { over, text: t, sound } => format!("bark over {over:#x}: {:?} [{sound}]", text(t)),
        Said::Bubble { text: t, sound } => format!("bark bubble: {:?} [{sound}]", text(t)),
        Said::Log { line } => format!("message log: {:?}", text(line)),
    }
}

fn int(a: &[Value], i: usize) -> Option<i32> {
    match a.get(i)? {
        Value::Int(v) => Some(*v),
        _ => None,
    }
}

fn object(a: &[Value], i: usize) -> Option<u32> {
    match a.get(i)? {
        Value::Object(v) => Some(*v),
        _ => None,
    }
}

/// The script routines (host.rs): SpeakOneLinerConversation and BarkString.
pub fn answer(runner: &mut Runner, observer: &mut dyn Observer, me: u32, name: &str, a: &[Value]) -> Option<Answer> {
    const BAD: Answer = Answer::NotModelled("arguments of unexpected types");
    match name {
        // : the resref (a string, "" without one) and the token target
        // (OBJECT_INVALID without one).
        // (presentation.rs runs the standalone flow: the pops, the caller's test; `apply` calls speak_one_liner.)
        "SpeakOneLinerConversation" => Some(crate::presentation::run(runner, observer, me, 417, a)),
        // : the object, the strref, then x and y with three or more arguments.
        "BarkString" => {
            let (Some(object), Some(strref)) = (object(a, 0), int(a, 1)) else { return Some(BAD) };
            let (x, y) = if a.len() >= 3 { (int(a, 2), int(a, 3)) } else { (Some(-1), Some(-1)) };
            let (Some(x), Some(y)) = (x, y) else { return Some(BAD) };
            bark_string(runner, observer, me, object, strref as u32, x, y);
            Some(Answer::Push(Vec::new()))
        }
        _ => None,
    }
}

