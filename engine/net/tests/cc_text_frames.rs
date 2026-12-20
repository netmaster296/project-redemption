use std::path::PathBuf;

use tsl_net::client::cc_text::{CcStep, Reg, Src, TokenText, steps};
use tsl_net::client::feedback::decode_frame;
use tsl_net::framelog::{Kind, Reader};

const DEFAULT_NETLOGS: &str = "";

#[test]
fn recorded_text_cases_become_expected_steps() {
    let dir = std::env::var_os("TSL_NETLOGS").map_or_else(|| PathBuf::from(DEFAULT_NETLOGS), PathBuf::from);
    let Ok(read) = std::fs::read_dir(&dir) else {
        eprintln!("no netlogs on this machine (TSL_NETLOGS); skipped");
        return;
    };
    // Per standalone kind: frames, frames whose case shows nothing, frames that show a line.
    let kinds = [3u8, 4, 7, 8, 0xb, 0x12, 0x14, 0x15, 0x16, 0x17];
    let (mut seen, mut quiet, mut shown) = ([0usize; 10], [0usize; 10], [0usize; 10]);
    let mut subs = std::collections::BTreeMap::<u16, usize>::new();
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
            let Some(i) = kinds.iter().position(|k| *k == kind) else { continue };
            let decoded = decode_frame(&frame.bytes).unwrap().expect("reads to its end");
            assert_eq!(decoded.consumed as usize, frame.bytes.len() - 3, "{name} kind {kind:#x}");
            seen[i] += 1;
            let s = steps(&decoded.message).expect("standalone");
            if kind == 0xb {
                // One AddFeedbackMessage, with data exactly for the sub-kinds that have a case.
                let [CcStep::Feedback { sub, data }] = s.as_slice() else { panic!("{name}: kind 0xb is one call") };
                *subs.entry(*sub).or_default() += 1;
                assert_eq!(data.is_some(), feedback_data_exists(*sub), "{name} sub {sub:#x}");
                shown[i] += 1;
                continue;
            }
            // Kinds 3 and 8 branch: count the shows of the arms too (at most one line per arm, kind 3 may add its debug line).
            let shows = s.iter().filter(|x| matches!(x, CcStep::Show { .. })).count();
            if kind == 3 || kind == 8 {
                assert_eq!(shows, 1, "{name} kind {kind:#x}");
                shown[i] += 1;
                continue;
            }
            assert!(shows <= 1, "{name} kind {kind:#x}");
            if shows == 0 {
                quiet[i] += 1;
                continue;
            }
            let flag = if kind == 0x12 { 1 } else { 0 };
            assert_eq!(*s.last().unwrap(), CcStep::Show { channel: 0x80, flag });
            match kind {
                4 => assert!(matches!(s[0], CcStep::Token { slot: 0, text: TokenText::ObjectName(_) })),
                7 => assert!(matches!(s[s.len() - 2], CcStep::Set { dst: Reg::Message, src: Src::Resolved(0x57e) })),
                0x12 => {
                    assert!(matches!(s[0], CcStep::Token { slot: 0, text: TokenText::ObjectName(_) }));
                    assert!(matches!(s[2], CcStep::Token { slot: 2, text: TokenText::ObjectName(_) }));
                }
                0x14 => assert!(matches!(s[0], CcStep::Token { slot: 0, text: TokenText::Resolved(0xa54a | 0xa54b) })),
                0x15 => {
                    assert_eq!(s.len(), 7);
                    assert!(matches!(s[2], CcStep::Token { slot: 2, text: TokenText::Gui(0x570 | 0x571) }));
                }
                0x16 => assert!(matches!(s[1], CcStep::Set { dst: Reg::Message, src: Src::Resolved(0xa4a5) })),
                _ => assert!(matches!(s.last_chunk::<2>(), Some([CcStep::Set { dst: Reg::Message, .. }, _]))),
            }
            shown[i] += 1;
        }
    }
    eprintln!("kind 0xb sub-kinds: {subs:x?}");
    for (i, kind) in kinds.iter().enumerate() {
        eprintln!("kind {kind:#x}: {} frames, {} show nothing, {} show a line", seen[i], quiet[i], shown[i]);
    }
}

/// The sub-kinds with a case of their own in the byte table at (cc_text's unit test pins the same list).
fn feedback_data_exists(sub: u16) -> bool {
    use tsl_net::client::feedback::Feedback;
    tsl_net::client::cc_text::feedback_data(&Feedback { sub, item: Some(tsl_net::client::feedback::ItemRef::Class(0)), ..Default::default() }).is_some()
}
