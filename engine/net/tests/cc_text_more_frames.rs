use std::path::PathBuf;

use tsl_net::client::cc_text::{CcStep, MessageLog, Reg, Src, Strings, TokenText, apply, steps};
use tsl_net::client::cc_text_more::{Handled, handle, result};
use tsl_net::client::feedback::{ClientFeedback, decode_frame};
use tsl_net::framelog::{Kind, Reader};

const DEFAULT_NETLOGS: &str = "";

struct Texts;

impl Strings for Texts {
    fn strref(&self, n: u32) -> String {
        format!("[{n:x}:<CUSTOM0>|<CUSTOM1>]")
    }
    fn gui(&self, n: u32) -> String {
        format!("g{n:x}")
    }
    fn object_name(&self, id: u32) -> Option<String> {
        (id & 1 == 0).then(|| format!("n{id:x}"))
    }
}

#[test]
fn every_recorded_cc_frame_has_expected_steps() {
    let dir = std::env::var_os("TSL_NETLOGS").map_or_else(|| PathBuf::from(DEFAULT_NETLOGS), PathBuf::from);
    let Ok(read) = std::fs::read_dir(&dir) else {
        eprintln!("no netlogs on this machine (TSL_NETLOGS); skipped");
        return;
    };
    let mut seen = std::collections::BTreeMap::<u8, (usize, usize)>::new();
    let mut log = MessageLog::new(Texts);
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(name.starts_with("frames-") && name.ends_with(".bin")) {
            continue;
        }
        let Ok(reader) = Reader::new(std::io::BufReader::new(std::fs::File::open(entry.path()).unwrap())) else { continue };
        for frame in reader.flatten() {
            if frame.kind() != Kind::S2c || frame.ours() || frame.bytes.len() < 3 || frame.bytes[1] != 0x12 {
                continue;
            }
            let kind = frame.bytes[2];
            let decoded = decode_frame(&frame.bytes).unwrap().expect("reads to its end");
            assert_eq!(decoded.consumed as usize, frame.bytes.len() - 3, "{name} kind {kind:#x}");
            let s = steps(&decoded.message).unwrap_or_else(|| panic!("{name}: kind {kind:#x} has no steps"));
            let shown = s.iter().filter(|x| matches!(x, CcStep::Show { .. } | CcStep::ShowReg { .. } | CcStep::Append { .. })).count();
            let counts = seen.entry(kind).or_default();
            counts.0 += 1;
            counts.1 += usize::from(shown > 0);
            match &decoded.message {
                ClientFeedback::K19 { values, .. } => {
                    if values[8] == u32::MAX || values[8] == 1 {
                        assert!(s.is_empty(), "{name}");
                    } else {
                        assert_eq!(s[0], CcStep::Set { dst: Reg::Text1, src: Src::Resolved(0xa4ad) }, "{name}");
                        assert!(matches!(s[1], CcStep::Token { slot: 0, text: TokenText::ObjectName(_) }));
                        assert_eq!(*s.last().unwrap(), CcStep::Show { channel: 0x80, flag: 0 });
                    }
                }
                ClientFeedback::K1a { values, .. } => {
                    if values[2] == 0 {
                        assert!(s.is_empty(), "{name}");
                    } else {
                        assert_eq!(s[s.len() - 2], CcStep::Set { dst: Reg::Message, src: Src::Resolved(0xa5b1) }, "{name}");
                        assert_eq!(shown, 1);
                    }
                }
                _ => {}
            }
            let before = (log.lines.len(), log.appended.len(), log.feedback.len());
            apply(&mut log, &decoded.message).unwrap();
            let after = (log.lines.len(), log.appended.len(), log.feedback.len());
            assert!(after.0 + after.1 + after.2 - before.0 - before.1 - before.2 <= 3, "{name} kind {kind:#x}");
            // The whole handler over the frame's body: the same steps and the case's return value (no test fails).
            let handled = handle(kind, &frame.bytes[3..]).expect("no wrapped string length");
            assert_eq!(handled, Handled { steps: s.clone(), result: result(kind) }, "{name} kind {kind:#x}");
            assert_eq!(result(kind), u32::from((1..=0x13).contains(&kind)));
        }
    }
    // Every line shown went to its buffer (the combat buffer for, the feedback buffer for
    // AppendToMsgBuffer), at most 64 kept.
    assert_eq!(log.gui.combat_buffer().len(), log.lines.iter().filter(|(_, t)| !t.is_empty()).count().min(64));
    assert_eq!(log.gui.message_buffer().len(), log.appended.iter().filter(|(_, t, _)| !t.is_empty()).count().min(64));
    for (kind, (frames, showing)) in &seen {
        eprintln!("kind {kind:#x}: {frames} frames, {showing} show a line");
    }
}
