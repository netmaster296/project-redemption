//! The recorded CC feedback messages (major 0x12 kind 0xb of the sessions' sidecars, `netlogs/frames-*.bin`;
//! `TSL_NETLOGS`) replayed through AddFeedbackMessage (tsl-render feedback.rs): each frame's case (tsl-net cc_text) gives
//! one AddFeedbackMessage call; its data object built as the case's setters build it; the text over the install's talk
//! table (the custom tokens substituted, the object names standing in as `name <id>`). Every sub-kind with a case shows
//! one line or, when the case hides it or the text is empty, none; no token is left unsubstituted where the case set it.
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use tsl_net::client::cc_text::{CcStep, DataSlot, DataText, steps};
use tsl_net::client::feedback::{ItemRef, decode_frame};
use tsl_net::framelog::{Kind, Reader};
use tsl_net::loc::LocWire;
use tsl_render::feedback::{
    Buffer, Column, Door, FeedbackHost, FeedbackObject, MessageData, OneShot, Placeable, Setter, TokenTable, add_feedback_message, has_case,
};

const DEFAULT_NETLOGS: &str = "";
const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

struct Host<'a> {
    tlk: &'a tsl_formats::tlk::Tlk,
    tokens: HashMap<u32, String>,
    shown: Vec<(Buffer, String)>,
}

impl Host<'_> {
    fn text(&self, strref: u32) -> String {
        let mut t = self.tlk.text(strref).unwrap_or_default();
        for (slot, v) in &self.tokens {
            t = t.replace(&format!("<CUSTOM{slot}>"), v);
        }
        t
    }
}

impl FeedbackHost for Host<'_> {
    fn player_creature(&mut self) -> Option<u32> {
        Some(0x8000_0001)
    }
    fn gui_string(&mut self, n: u32) -> Vec<u8> {
        self.text(n).into_bytes()
    }
    fn resolve(&mut self, s: u32) -> Vec<u8> {
        self.text(s).into_bytes()
    }
    fn set_custom_token(&mut self, table: TokenTable, slot: u32, text: &[u8]) {
        if table == TokenTable::Tlk {
            self.tokens.insert(slot, String::from_utf8_lossy(text).into_owned());
        }
    }
    fn object_name(&mut self, id: u32) -> Option<Vec<u8>> {
        Some(format!("name {id:x}").into_bytes())
    }
    fn spell(&mut self, _: i32) -> bool {
        true
    }
    fn spell_name_text(&mut self, spell: i32) -> Vec<u8> {
        format!("spell {spell}").into_bytes()
    }
    fn door(&mut self, _: u32) -> Option<Door> {
        None
    }
    fn placeable(&mut self, _: u32) -> Option<Placeable> {
        None
    }
    fn two_da_int(&mut self, _: Column, _: i32) -> i32 {
        0
    }
    fn two_da_string(&mut self, _: Column, _: i32) -> Vec<u8> {
        Vec::new()
    }
    fn play_one_shot(&mut self, _: &OneShot) {}
    fn set_feedback_info(&mut self, _: FeedbackObject, _: u32, _: &[u8]) {}
    fn show(&mut self, buffer: Buffer, text: &[u8], _: u32, _: u8) {
        self.shown.push((buffer, String::from_utf8_lossy(text).into_owned()));
    }
}

/// The data object the case's setters build (a loc string by reference reads as its text; a class item as its class).
fn data_of(slots: &[DataSlot], tlk: &tsl_formats::tlk::Tlk) -> MessageData {
    let setters: Vec<Setter> = slots
        .iter()
        .map(|s| match s {
            DataSlot::Int { index, value } => Setter::Int(*index, *value),
            DataSlot::Object { index, id } => Setter::Object(*index, *id),
            DataSlot::Float { index, bits } => Setter::Float(*index, f32::from_bits(*bits)),
            DataSlot::Text { index, text } => Setter::String(
                *index,
                match text {
                    DataText::Bytes(b) => b.clone(),
                    DataText::Item(ItemRef::Named(LocWire::Text(t))) => t.clone(),
                    DataText::Item(ItemRef::Named(LocWire::StrRef { strref, .. })) => tlk.text(*strref).unwrap_or_default().into_bytes(),
                    DataText::Item(ItemRef::Class(c)) => format!("class {c}").into_bytes(),
                },
            ),
        })
        .collect();
    MessageData::from_setters(&setters)
}

#[test]
fn recorded_feedback_messages_show_the_game_s_lines() {
    let dir = std::env::var_os("TSL_NETLOGS").map_or_else(|| PathBuf::from(DEFAULT_NETLOGS), PathBuf::from);
    let Ok(read) = std::fs::read_dir(&dir) else {
        eprintln!("no netlogs on this machine (TSL_NETLOGS); skipped");
        return;
    };
    let Ok(install) = tsl_formats::Install::open(INSTALL) else {
        eprintln!("no install; skipped");
        return;
    };
    let tlk = install.talk_table().expect("dialog.tlk");
    let mut host = Host { tlk: &tlk, tokens: HashMap::new(), shown: Vec::new() };
    let mut by_sub: BTreeMap<u16, (usize, usize, String)> = BTreeMap::new();
    let mut frames = 0;
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(name.starts_with("frames-") && name.ends_with(".bin")) {
            continue;
        }
        let Ok(reader) = Reader::new(std::io::BufReader::new(std::fs::File::open(entry.path()).unwrap())) else { continue };
        for frame in reader.flatten() {
            if frame.kind() != Kind::S2c || frame.ours() || frame.bytes.len() < 3 || frame.bytes[1] != 0x12 || frame.bytes[2] != 0xb {
                continue;
            }
            let decoded = decode_frame(&frame.bytes).unwrap().expect("reads to its end");
            let s = steps(&decoded.message).expect("standalone");
            let [CcStep::Feedback { sub, data }] = s.as_slice() else { panic!("{name}: kind 0xb is one call") };
            frames += 1;
            let d = data.as_ref().map(|slots| data_of(slots, &tlk));
            host.shown.clear();
            add_feedback_message(&mut host, *sub, d.as_ref(), b"");
            let e = by_sub.entry(*sub).or_default();
            e.0 += 1;
            assert!(host.shown.len() <= 1, "{name} sub {sub:#x}: {:?}", host.shown);
            if let Some((_, line)) = host.shown.first() {
                e.1 += 1;
                assert!(has_case(*sub), "{name}: a line from the default ({sub:#x})");
                assert!(!line.contains("<CUSTOM"), "{name} sub {sub:#x}: {line}");
                e.2 = line.clone();
            }
        }
    }
    for (sub, (n, shown, line)) in &by_sub {
        eprintln!("sub-kind {sub:#04x}: {n} frames, {shown} lines; last: {line}");
    }
    eprintln!("{frames} recorded feedback messages replayed");
}
