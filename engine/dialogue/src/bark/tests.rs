use std::collections::{BTreeMap, HashMap};

use tsl_world::loc::Loc;

use super::*;
use crate::flow::{Params, Player, Ret};
use crate::model::{AlienVoice, Dlg};

const PLAYER: u32 = 0x7fff_fff9;
const OWNER: u32 = 2;
const NPC: u32 = 7;
/// A door: an object that resolves but isn't a creature (no gender of its own).
const DOOR: u32 = 9;

/// The world around a one-liner: objects, the conditions' answers by script name, and every
/// call made in order.
#[derive(Default)]
struct World {
    fields: HashMap<Field, u32>,
    objects: HashMap<u32, Class>,
    /// CheckScript's answers by script (missing: 1).
    answers: HashMap<Res, u32>,
    params: Vec<Params>,
    genders: HashMap<u32, u8>,
    language: u8,
    nearest: HashMap<Vec<u8>, u32>,
    text: Vec<u8>,
    exists: u8,
    own: Res,
    calls: Vec<Call>,
    // BarkWorld
    talk: HashMap<u32, (Vec<u8>, Res)>,
    rolls: Vec<i32>,
    log: bool,
    names: HashMap<u32, Vec<u8>>,
    in_conversation: bool,
    area: Vec<u32>,
    party: HashMap<u32, u32>,
    reputations: HashMap<u32, i32>,
    clients: Vec<u32>,
}

impl Host for World {
    fn get(&mut self, f: Field) -> u32 {
        self.fields.get(&f).copied().unwrap_or(0)
    }
    fn set(&mut self, f: Field, value: u32) {
        self.fields.insert(f, value);
    }
    fn players(&mut self) -> Vec<Player> {
        Vec::new()
    }
    fn clear_players(&mut self) {}
    fn set_params(&mut self, p: Params) {
        self.params.push(p);
    }
    fn object_id(&mut self) -> u32 {
        OWNER
    }
    fn object_tag(&mut self) -> Option<Vec<u8>> {
        Some(b"owner".to_vec())
    }
    fn is_creature(&mut self) -> bool {
        true
    }
    fn object_class(&mut self, id: u32) -> Class {
        self.objects.get(&id).copied().unwrap_or(Class::Missing)
    }
    fn as_object(&mut self, id: u32) -> Option<u32> {
        (self.object_class(id) != Class::Missing).then_some(id)
    }
    fn area_objects(&mut self, _: u32) -> Option<Vec<u32>> {
        None
    }
    fn player_creature(&mut self) -> u32 {
        PLAYER
    }
    fn client_id(&mut self, id: u32) -> u32 {
        id ^ 0x8000_0000
    }
    fn animated_cut(&mut self) -> bool {
        false
    }
    fn node_text(&mut self, _: NodeAt, _: u8) -> Vec<u8> {
        self.text.clone()
    }
    fn call(&mut self, c: Call, _: At) -> Ret {
        let r = match &c {
            Call::CheckScript { script, .. } => Ret::of(self.answers.get(script).copied().unwrap_or(1)),
            _ => Ret::default(),
        };
        self.calls.push(c);
        r
    }
    fn nearest_by_name(&mut self, from: u32, tag: &[u8], range: f32) -> u32 {
        assert_eq!((from, range.to_bits()), (PLAYER, 0), "GetNearestObjectByName on the player's creature, range 0.0");
        self.nearest.get(tag).copied().unwrap_or(INVALID_OBJECT)
    }
    fn sound_exists(&mut self, _: u32) -> u8 {
        self.exists
    }
    fn player_of(&mut self, creature: u32) -> Option<(u32, u32)> {
        (creature == PLAYER).then_some((1, PLAYER))
    }
    fn gender(&mut self, creature: u32) -> Option<u8> {
        self.genders.get(&creature).copied()
    }
    fn default_language(&mut self) -> u8 {
        self.language
    }
    fn own_conversation(&mut self) -> Res {
        self.own
    }
}

impl BarkWorld for World {
    fn loc(&mut self, text: Option<&LocText>) -> Loc {
        crate::text::loc(text, &tsl_world::NoTalk)
    }
    fn fetch(&mut self, strref: u32, _: u8) -> (Vec<u8>, Res) {
        self.talk.get(&strref).cloned().unwrap_or_default()
    }
    fn rand(&mut self) -> i32 {
        self.rolls.remove(0)
    }
    fn log_barks(&mut self) -> bool {
        self.log
    }
    fn client_creature_name(&mut self, client: u32) -> Option<Vec<u8>> {
        self.names.get(&client).cloned()
    }
    fn gui_in_conversation(&mut self) -> bool {
        self.in_conversation
    }
    fn module_area_objects(&mut self) -> Vec<u32> {
        self.area.clone()
    }
    fn party_member(&mut self, id: u32) -> u32 {
        self.party.get(&id).copied().unwrap_or(0)
    }
    fn reputation(&mut self, id: u32, of: u32) -> i32 {
        assert_eq!(of, PLAYER);
        self.reputations.get(&id).copied().unwrap_or(50)
    }
    fn has_client_creature(&mut self, id: u32) -> bool {
        self.clients.contains(&id)
    }
}

fn res(text: &str) -> Res {
    res_from_text(text.as_bytes())
}

/// A test entry: Speaker, reply count, Text, sound, Script.
#[derive(Clone, Default)]
struct Entry {
    speaker: Vec<u8>,
    links: u32,
    text: Option<LocText>,
    sound: Res,
    script: Res,
}

/// A test starting link: Index, Active/Not, Active2/Not2, Logic.
#[derive(Clone)]
struct Start {
    index: u32,
    active: Res,
    not: bool,
    active2: Res,
    not2: bool,
    logic: i32,
}

#[derive(Clone, Default)]
struct Lines {
    entries: Vec<Entry>,
    starting: Vec<Start>,
}

impl Nodes for Lines {
    fn entry_count(&self) -> u32 {
        self.entries.len() as u32
    }
    fn start_count(&self) -> u32 {
        self.starting.len() as u32
    }
    fn link_count(&self, n: NodeAt) -> u32 {
        match n {
            NodeAt::Entry(i) => self.entries.get(i as usize).map_or(0, |e| e.links),
            NodeAt::Reply(_) => 0,
        }
    }
    fn link_index(&self, at: LinkAt) -> u32 {
        match at {
            LinkAt::Start(i) => self.starting[i as usize].index,
            _ => 0,
        }
    }
    fn link_script(&self, at: LinkAt, which: Which) -> Res {
        match at {
            LinkAt::Start(i) => if which == Which::Active { self.starting[i as usize].active } else { self.starting[i as usize].active2 },
            _ => [0; 16],
        }
    }
    fn link_params(&self, _: LinkAt, _: Which) -> Params {
        Params { ints: [1, 2, 3, 4, 5], text: b"s".to_vec() }
    }
    fn link_not(&self, at: LinkAt, which: Which) -> bool {
        match at {
            LinkAt::Start(i) => if which == Which::Active { self.starting[i as usize].not } else { self.starting[i as usize].not2 },
            _ => false,
        }
    }
    fn link_logic(&self, at: LinkAt) -> i32 {
        match at {
            LinkAt::Start(i) => self.starting[i as usize].logic,
            _ => 0,
        }
    }
    fn display_inactive(&self, _: LinkAt) -> bool {
        false
    }
    fn speaker(&self, entry: u32) -> Vec<u8> {
        self.entries.get(entry as usize).map_or_else(Vec::new, |e| e.speaker.clone())
    }
    fn listener(&self, _: NodeAt) -> Vec<u8> {
        Vec::new()
    }
    fn node_script(&self, n: NodeAt, which: Which) -> Res {
        match (n, which) {
            (NodeAt::Entry(i), Which::Active) => self.entries.get(i as usize).map_or([0; 16], |e| e.script),
            _ => [0; 16],
        }
    }
    fn node_params(&self, _: NodeAt, _: Which) -> Params {
        Params::default()
    }
    fn quest(&self, _: NodeAt) -> (Vec<u8>, u32) {
        (Vec::new(), 0)
    }
    fn plot(&self, _: NodeAt) -> (i32, u32) {
        (-1, 0)
    }
    fn wait_flags(&self, _: NodeAt) -> u32 {
        0
    }
    fn delay(&self, _: NodeAt) -> u32 {
        u32::MAX
    }
    fn delay_source(&self, _: NodeAt) -> u32 {
        u32::MAX
    }
    fn unskippable(&self, _: NodeAt) -> u32 {
        0
    }
    fn sound_exists(&self, _: NodeAt) -> u8 {
        0
    }
    fn end_script(&self, _: bool) -> Res {
        [0; 16]
    }
    fn text(&self, n: NodeAt) -> Option<LocText> {
        match n {
            NodeAt::Entry(i) => self.entries.get(i as usize).and_then(|e| e.text.clone()),
            NodeAt::Reply(_) => None,
        }
    }
    fn sound(&self, n: NodeAt) -> Res {
        match n {
            NodeAt::Entry(i) => self.entries.get(i as usize).map_or([0; 16], |e| e.sound),
            NodeAt::Reply(_) => [0; 16],
        }
    }
}

fn entry(speaker: &str) -> Entry {
    Entry { speaker: speaker.as_bytes().to_vec(), ..Entry::default() }
}

fn link(index: u32, active: &str, not: bool, active2: &str, not2: bool, logic: i32) -> Start {
    Start { index, active: res(active), not, active2: res(active2), not2, logic }
}

/// A one-liner DLG: starting links 0..3 to entries 0..3; entry 0 spoken by "Bastila", 1 by the
/// owner under c_fails, 2 by the owner (Not of c_fails) with Text strref 42 and a string, sound
/// "vo_line", Script "a_line", 3 the same without conditions.
fn one_liner_dlg() -> Lines {
    let e2 = Entry {
        text: Some(LocText { strref: 42, strings: vec![(0, b"Hello there".to_vec())] }),
        sound: res("vo_line"),
        script: res("a_line"),
        ..Entry::default()
    };
    Lines {
        entries: vec![entry("Bastila"), entry(""), e2, entry("")],
        starting: vec![link(0, "", false, "", false, 0), link(1, "c_fails", false, "", false, 0), link(2, "c_fails", true, "", false, 0), link(3, "", false, "", false, 0)],
    }
}

#[test]
fn the_pick_skips_spoken_entries_and_failing_links() {
    let d = one_liner_dlg();
    let mut w = World { answers: HashMap::from([(res("c_fails"), 0)]), ..World::default() };
    assert_eq!(one_liner_entry(&mut w, &d), Some(2));
    let checks = Call::CheckScript { obj: OWNER, script: res("c_fails"), params: Some(Params { ints: [1, 2, 3, 4, 5], text: b"s".to_vec() }) };
    assert_eq!(w.calls, [checks.clone(), checks]);
    assert_eq!(w.params.len(), 2, "the parameters before each CheckScript");
}

/// An entry with replies is passed over after its conditions ran.
#[test]
fn an_entry_with_replies_is_passed_over() {
    let mut d = one_liner_dlg();
    d.entries[2].links = 1;
    let mut w = World { answers: HashMap::from([(res("c_fails"), 0)]), ..World::default() };
    assert_eq!(one_liner_entry(&mut w, &d), Some(3));
    assert_eq!(w.calls.len(), 2);
    // Nothing passes: None.
    d.starting.truncate(3);
    let mut w = World { answers: HashMap::from([(res("c_fails"), 0)]), ..World::default() };
    assert_eq!(one_liner_entry(&mut w, &d), None);
}

#[test]
fn the_logic_joins_both_scripts() {
    let mut d = one_liner_dlg();
    d.starting = vec![link(2, "c_pass", false, "c_fails", false, 0), link(3, "c_pass", false, "c_fails", false, 1)];
    let mut w = World { answers: HashMap::from([(res("c_fails"), 0)]), ..World::default() };
    assert_eq!(one_liner_entry(&mut w, &d), Some(3));
    let names: Vec<Res> = w.calls.iter().filter_map(|c| if let Call::CheckScript { script, .. } = c { Some(*script) } else { None }).collect();
    assert_eq!(names, [res("c_pass"), res("c_fails"), res("c_pass"), res("c_fails")]);
}

#[test]
fn speak_one_liner_sends_the_line_and_runs_its_script() {
    let mut w = World { answers: HashMap::from([(res("c_fails"), 0)]), own: res("own_dlg"), genders: HashMap::from([(PLAYER, 1)]), ..World::default() };
    let mut loaded = Vec::new();
    let r = speak_one_liner(&mut w, &mut World::default(), b"", PLAYER, &mut |name| {
        loaded.push(*name);
        Some(Box::new(one_liner_dlg()))
    });
    assert_eq!(r, 1);
    assert_eq!(loaded, [res("own_dlg")]);
    let text = crate::text::loc(Some(&LocText { strref: 42, strings: vec![(0, b"Hello there".to_vec())] }), &tsl_world::NoTalk);
    assert_eq!(text, Loc { strref: 42, strings: vec![(0, b"Hello there".to_vec())], fetched: false });
    assert_eq!(
        w.calls[2..],
        [
            Call::OneLinerChat { speaker: OWNER, text, target: PLAYER, language: 1, sound: res("vo_line") },
            Call::RunScript { obj: OWNER, script: res("a_line"), params: None },
        ]
    );
    // No target: byte.
    let mut w = World { answers: HashMap::from([(res("c_fails"), 0)]), ..World::default() };
    speak_one_liner(&mut w, &mut World::default(), b"named", INVALID_OBJECT, &mut |name| {
        assert_eq!(*name, res("named"));
        Some(Box::new(one_liner_dlg()))
    });
    assert!(matches!(w.calls[2], Call::OneLinerChat { language: 0, target: INVALID_OBJECT, .. }));
    for target in [DOOR, INVALID_OBJECT] {
        let mut w = World { answers: HashMap::from([(res("c_fails"), 0)]), language: 3, ..World::default() };
        speak_one_liner(&mut w, &mut World::default(), b"named", target, &mut |_| Some(Box::new(one_liner_dlg())));
        assert!(matches!(w.calls[2], Call::OneLinerChat { language: 3, .. }), "{target:#x}: {:?}", w.calls[2]);
    }
    // No DLG of its own: 0 and no load; a load that fails: 0 and no calls.
    let mut w = World::default();
    assert_eq!(speak_one_liner(&mut w, &mut World::default(), b"", PLAYER, &mut |_| panic!("no load for an empty resref")), 0);
    assert_eq!(speak_one_liner(&mut w, &mut World::default(), b"gone", PLAYER, &mut |_| None), 0);
    assert!(w.calls.is_empty());
}

#[test]
fn the_bark_goes_over_the_owner_and_ends_the_conversation() {
    let mut d = one_liner_dlg();
    d.entries[0].speaker.clear();
    d.entries[2].sound = [0; 16];
    let mut w = World {
        objects: HashMap::from([(PLAYER, Class::Creature), (OWNER, Class::Creature)]),
        text: b"Hello there".to_vec(),
        talk: HashMap::from([(42, (b"(from the table)".to_vec(), res("tlk_vo")))]),
        ..World::default()
    };
    w.fields.insert(Field::Owner, OWNER);
    let mut bw = World { talk: w.talk.clone(), ..World::default() };
    bark(&mut w, &mut bw, &d, 2);
    assert_eq!(
        w.calls,
        [
            Call::BarkFade,
            Call::ClientBark { client: OWNER ^ 0x8000_0000, text: b"Hello there".to_vec(), sound: res("tlk_vo") },
            Call::EndScript { obj: OWNER, flag: 1 },
        ]
    );
    assert_eq!(w.get(Field::Ended), 1);
}

#[test]
fn the_bark_takes_entry_zeros_speaker_and_an_alien_variant() {
    let d = one_liner_dlg();
    let mut w = World {
        objects: HashMap::from([(PLAYER, Class::Creature)]),
        nearest: HashMap::from([(b"Bastila".to_vec(), NPC)]),
        text: b"Hi".to_vec(),
        exists: 2,
        ..World::default()
    };
    w.fields.insert(Field::Owner, OWNER);
    let client = NPC ^ 0x8000_0000;
    let mut bw = World { rolls: vec![0x7ffd], log: true, names: HashMap::from([(client, b"Bastila Shan".to_vec())]), ..World::default() };
    bark(&mut w, &mut bw, &d, 2);
    // 0x7ffd % 3 + 1 = 3.
    assert_eq!(
        w.calls,
        [
            Call::BarkFade,
            Call::ClientBark { client, text: b"Hi".to_vec(), sound: res("vo_line3") },
            Call::BarkLog { line: b"Bastila Shan: Hi".to_vec() },
        ]
    );
    assert_eq!(w.get(Field::Ended), 0);
    // No player's creature: nothing after the fade.
    let mut w = World { exists: 2, ..World::default() };
    bark(&mut w, &mut World { rolls: vec![1], ..World::default() }, &d, 2);
    assert_eq!(w.calls, [Call::BarkFade]);
}

/// CResRef::operator+=: CopyToString, operator+, LowerCase, then at most 16 bytes.
#[test]
fn res_append_lowercases_and_cuts() {
    let mut r = [0u8; 16];
    r[..5].copy_from_slice(b"AbC_1");
    assert_eq!(&res_append(&r, b"2")[..7], b"abc_12\0");
    let full = *b"0123456789abcdef";
    assert_eq!(res_append(&full, b"9"), full);
}

#[test]
fn action_bark_string_barks_the_strref() {
    let mut w = World { talk: HashMap::from([(125708, (b"Mines!".to_vec(), res("mine_vo")))]), ..World::default() };
    let mut bw = World { talk: w.talk.clone(), ..World::default() };
    assert_eq!(action_bark_string(&mut w, &mut bw, 125708), ACTION_DONE);
    assert_eq!(w.calls, [Call::ClientBark { client: OWNER ^ 0x8000_0000, text: b"Mines!".to_vec(), sound: res("mine_vo") }]);
}

#[test]
fn bark_string_as_recorded() {
    let talk = HashMap::from([(125708, (b"text".to_vec(), [0; 16]))]);
    let mut w = World::default();
    assert_eq!(bark_string(&mut w, &mut World { talk: talk.clone(), ..World::default() }, INVALID_OBJECT, 125708, -1, -1), 0);
    assert_eq!(w.calls, [Call::BarkPosition { x: -1, y: -1 }, Call::BarkBubble { text: b"text".to_vec(), sound: [0; 16] }]);
    let mut w = World::default();
    bark_string(&mut w, &mut World { talk: talk.clone(), ..World::default() }, NPC, 125708, 10, 20);
    assert_eq!(w.calls, [Call::BarkPosition { x: 10, y: 20 }, Call::ClientBark { client: NPC ^ 0x8000_0000, text: b"text".to_vec(), sound: [0; 16] }]);
    let mut w = World::default();
    bark_string(&mut w, &mut World { talk, in_conversation: true, ..World::default() }, NPC, 125708, 10, 20);
    assert_eq!(w.calls, [Call::BarkPosition { x: 10, y: 20 }]);
}

#[test]
fn clear_hostile_clears_the_hostiles_outside_the_party() {
    let (a, b, c, d, e) = (10, 11, 12, 13, 14);
    let mut w = World { objects: HashMap::from([(a, Class::Creature), (b, Class::Creature), (c, Class::Creature), (d, Class::Placeable), (e, Class::Creature)]), ..World::default() };
    let mut bw = World {
        area: vec![a, b, c, d, e, 99],
        party: HashMap::from([(b, 1)]),
        reputations: HashMap::from([(a, 10), (b, 0), (c, 11), (d, 0), (e, 0)]),
        clients: vec![a],
        ..World::default()
    };
    clear_hostile(&mut w, &mut bw);
    assert_eq!(w.calls, [Call::ClearActions { obj: a }, Call::ClientClearActions { obj: a }, Call::ClearActions { obj: e }]);
}

// --- the install's dialogues ---------------------------------------------------------------------------

struct Tables2da {
    emotion: Option<tsl_formats::twoda::TwoDA>,
    alien: Option<tsl_formats::twoda::TwoDA>,
}

impl AlienVoice for Tables2da {
    fn emotion_label(&mut self, emotion: i32) -> Option<Vec<u8>> {
        let v = self.emotion.as_ref()?.get(usize::try_from(emotion).ok()?, "LABEL")?;
        (!v.is_empty() && v != "****").then(|| v.as_bytes().to_vec())
    }
    fn voice(&mut self, race: i32, label: &[u8]) -> Option<Vec<u8>> {
        let v = self.alien.as_ref()?.get(usize::try_from(race).ok()?, std::str::from_utf8(label).ok()?)?;
        (!v.is_empty() && v != "****").then(|| v.as_bytes().to_vec())
    }
}

/// Every DLG of the install loaded as SpeakOneLinerConversation loads it (no links), with every
/// CheckScript answering 1 and with every one answering 0: the line is the one tsl-formats' own
/// parse of the GFF gives under rules (Speaker empty; Active/Not, Active2/Not2
/// Logic; the entry's RepliesList empty: LoadDialog sets the count without the links).
#[test]
fn every_dialogue_of_the_install_picks_its_line() {
    use tsl_formats::gff::{Gff, Value};
    use tsl_formats::{Archive, Install, ResType};
    let Some(install) = crate::game_dir().and_then(|dir| Install::open(dir).ok()) else {
        eprintln!("no install: skipped");
        return;
    };
    let dlg = ResType::from_extension("dlg").unwrap();
    let tda = ResType::from_extension("2da").unwrap();
    let table = |name: &str| install.bif_resource(name, tda).ok().flatten().and_then(|b| tsl_formats::twoda::TwoDA::parse(&b).ok());
    let mut voice = Tables2da { emotion: table("emotion"), alien: table("alienvo") };
    let mut seen = BTreeMap::new();
    for path in install.archive_paths().unwrap_or_default() {
        let Ok(archive) = Archive::open(&path) else { continue };
        for e in archive.entries.iter().filter(|e| e.restype == dlg) {
            if let Ok(bytes) = archive.read(e) {
                seen.entry(e.resref.as_str().to_ascii_lowercase()).or_insert(bytes);
            }
        }
    }
    for bif in &install.bifs {
        for e in bif.entries.iter().filter(|e| e.restype == dlg) {
            if let Ok(bytes) = bif.read(e) {
                seen.entry(e.resref.as_str().to_ascii_lowercase()).or_insert(bytes);
            }
        }
    }
    let (mut checked, mut lines, mut conditional) = (0, 0, 0);
    for (name, bytes) in &seen {
        let Ok(gff) = Gff::parse(bytes) else { continue };
        let Ok(file) = tsl_world::gff::File::new(bytes).ok_or(()) else { continue };
        let d = Dlg::load(&file, &res(name), false, &mut voice);
        if !d.ok {
            continue;
        }
        assert!(d.entries.iter().all(|e| e.links.is_empty()), "{name}: links loaded without the second argument");
        // The independent reading: StartingList's Index/Active/Active2, EntryList's Speaker.
        let root = &gff.root;
        let list = |s: &tsl_formats::gff::Struct, label: &str| match s.get(label) {
            Some(Value::List(l)) => l.clone(),
            _ => Vec::new(),
        };
        let text = |s: &tsl_formats::gff::Struct, label: &str| match s.get(label) {
            Some(Value::String(t)) => t.as_bytes().to_vec(),
            Some(Value::ResRef(t)) => t.as_str().as_bytes().to_vec(),
            _ => Vec::new(),
        };
        let int = |s: &tsl_formats::gff::Struct, label: &str| match s.get(label) {
            Some(Value::Dword(v)) => *v as i64,
            Some(Value::Int(v)) => *v as i64,
            Some(Value::Byte(v)) => *v as i64,
            _ => 0,
        };
        let index = |s: &tsl_formats::gff::Struct| match s.get("Index") {
            Some(Value::Dword(v)) => *v as usize,
            _ => usize::MAX,
        };
        let entries = list(root, "EntryList");
        let starting = list(root, "StartingList");
        let speaker_empty = |i: usize| entries.get(i).is_none_or(|e| text(e, "Speaker").is_empty());
        let no_replies = |i: usize| entries.get(i).is_none_or(|e| list(e, "RepliesList").is_empty());
        // test with every CheckScript answering `answer`: a set script gives
        // (answer!= 0)!= Not; none set passes; both: Logic 0 needs both.
        let passes = |l: &tsl_formats::gff::Struct, answer: bool| {
            let one = |script: &str, not: &str| (!text(l, script).is_empty()).then(|| answer != (int(l, not) != 0));
            match (one("Active", "Not"), one("Active2", "Not2")) {
                (None, None) => true,
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (Some(a), Some(b)) => if int(l, "Logic") == 0 { a && b } else { a || b },
            }
        };
        let want_pass = starting.iter().find(|l| speaker_empty(index(l)) && passes(l, true) && no_replies(index(l))).map(index);
        let want_fail = starting.iter().find(|l| speaker_empty(index(l)) && passes(l, false) && no_replies(index(l))).map(index);
        let mut pass = World::default();
        let got_pass = one_liner_entry(&mut pass, &d);
        let mut fail = World { answers: d.starting.iter().flat_map(|l| [(l.active, 0), (l.active2, 0)]).collect(), ..World::default() };
        let got_fail = one_liner_entry(&mut fail, &d);
        assert_eq!(got_pass.map(|e| e as usize), want_pass, "{name}: every condition passing");
        assert_eq!(got_fail.map(|e| e as usize), want_fail, "{name}: every condition failing");
        checked += 1;
        lines += got_pass.is_some() as usize;
        if got_pass.is_some() && std::env::var_os("BARK_LIST").is_some() {
            eprintln!("{name}: entry {got_pass:?} (failing conditions: {got_fail:?})");
        }
        conditional += (got_pass != got_fail) as usize;
    }
    eprintln!("{checked} dialogues: {lines} have a line to speak, {conditional} of them only under a condition");
    assert!(checked > 1000, "{checked}");
}
