//! The simulation's frames to its client, counted: loads a save, turns client updates on
//! (`Runner::enable_client_updates`, the frame check always on), runs `seconds` of game time at
//! 30 frames a second with the client's side pumped every frame (as redemption will be), and
//! prints what the client got by message and by record kind and object type, the frame check's
//! line, the client update's tallies and every
//! log line on the way. `TSL_CLIENT_FRAMES=DIR` also writes the frames as a netlogs sidecar.
//!
//! `cargo run --release -p tsl-sim --example client_frames -- <save folder> <seconds>`
//! . The save is only read.

use std::collections::BTreeMap;
use std::path::PathBuf;

use tsl_net::client::decode_with;
use tsl_net::ids::PlayerId;
use tsl_session::owner::{Outbound, Owner};
use tsl_sim::client_link::{FrameCheck, KnownObjects};
use tsl_sim::client_update;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;

const FRAME_US: u64 = 33_333;

/// The client's side as this example has it: every frame read as the game's client reads it
/// counted.
#[derive(Default)]
struct Counter {
    view: KnownObjects,
    frames: u64,
    by_message: BTreeMap<(u8, u8), u64>,
    /// (record kind, object type or 0 where the record has none read here).
    by_record: BTreeMap<(u8, u8), u64>,
    undecoded: BTreeMap<String, u64>,
    /// The 'W' trailers' stages.
    stages: BTreeMap<u8, u64>,
}

impl Owner for Counter {
    fn player_list_change(&mut self, _out: &mut dyn Outbound, _player: PlayerId, _joined: bool, _flags: u32) -> u32 {
        0
    }
    fn handle_message(&mut self, _out: &mut dyn Outbound, _player: PlayerId, frame: &[u8], _flags: u32) -> u32 {
        self.frames += 1;
        *self.by_message.entry((frame[1], frame[2])).or_default() += 1;
        match decode_with(frame, &self.view) {
            Ok(d) => {
                for r in &d.records {
                    let at = 3 + r.start as usize;
                    let bytes = &frame[at..at + r.consumed as usize];
                    let object_type = match r.kind {
                        // 'P': the BYTE 5 after the kind.
                        b'A' | b'U' | b'P' => bytes.get(1).copied().unwrap_or(0),
                        b'W' => {
                            *self.stages.entry(bytes.get(1).copied().unwrap_or(0)).or_default() += 1;
                            0
                        }
                        _ => 0,
                    };
                    *self.by_record.entry((r.kind, object_type)).or_default() += 1;
                    if r.kind == b'A' && bytes.len() >= 6 {
                        let id = u32::from_le_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]) & 0x7fff_ffff;
                        match bytes[1] {
                            5 => _ = self.view.creatures.insert(id),
                            10 => _ = self.view.doors.insert(id),
                            7 => self.view.trigger_created(&r.value),
                            _ => {}
                        }
                    }
                }
            }
            Err(e) => *self.undecoded.entry(format!("{}/{} {:?}", frame[1], frame[2], e.reason)).or_default() += 1,
        }
        if (frame[1], frame[2]) == (3, 8) {
            self.view.forget_objects();
        }
        1
    }
}

fn kind_name(kind: u8, object_type: u8) -> String {
    let t = match object_type {
        0 => "",
        5 => " creature",
        6 => " item",
        7 => " trigger",
        9 => " placeable",
        10 => " door",
        0xb => " aoe",
        _ => " other",
    };
    if object_type == 0 { format!("'{}'", kind as char) } else { format!("'{}'{t} ({object_type})", kind as char) }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(save), Some(seconds)) = (args.first().map(PathBuf::from), args.get(1).and_then(|s| s.parse::<f64>().ok())) else {
        eprintln!("usage: client_frames <save folder> <seconds>");
        std::process::exit(2);
    };
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    let defs = tsl_sim::script::definitions(&game).expect("the install's script definitions");
    let server = Server::load_save(&game, &save).unwrap_or_else(|e| panic!("{}: {e}", save.display()));
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    r.enable_client_updates();
    // The link read TSL_CLIENT_FRAMES itself (`Link::new`); the check is on here whatever
    // TSL_CLIENT_CHECK says.
    let link = &mut r.client_state_mut().unwrap().link;
    if link.check.is_none() {
        link.check = Some(FrameCheck::default());
    }
    println!("client_frames: {} ({}), {seconds} s at {} us a frame", save.display(), r.server.module.name, FRAME_US);
    let mut client = Counter::default();
    // The client's base items: a 'P' record's equip
    // records read by them.
    client.view.base_items = client_update::appearance::base_item_shapes(&r);
    let frames = (seconds * 1_000_000.0 / FRAME_US as f64).round() as u64;
    for _ in 0..frames {
        // The client's pump first, as the game's client MainLoop runs before the server's: the
        // frames the server wrote last frame.
        r.client_state_mut().unwrap().link.pump_client(&mut client);
        r.frame(FRAME_US, &mut lenient);
        for line in client_update::take_log(&mut r) {
            println!("{line}");
        }
    }
    r.client_state_mut().unwrap().link.pump_client(&mut client);
    for line in client_update::take_log(&mut r) {
        println!("{line}");
    }
    println!("client_frames: the client got {} frames", client.frames);
    for ((major, minor), n) in &client.by_message {
        println!("  message {major}/{minor}: {n}");
    }
    for ((kind, object_type), n) in &client.by_record {
        println!("  record {}: {n}", kind_name(*kind, *object_type));
    }
    for (stage, n) in &client.stages {
        println!("  'W' stage {stage:#x}: {n}");
    }
    for (why, n) in &client.undecoded {
        println!("  not decoded {why}: {n}");
    }
    let c = r.client_state_mut().unwrap();
    if let Some(s) = c.link.frames.as_mut() {
        let _ = s.flush();
        println!("client_frames: sidecar {} ({} frames)", s.path.display(), s.written);
    }
    let st = &c.link.stats;
    println!(
        "client_frames: link: {} sent ({} bytes), {} refused, {} to the client, {} to the server; ring overflows {}, faults {}",
        st.sent, st.sent_bytes, st.refused, st.to_client, st.to_server, c.link.net.overflows, c.link.net.faults
    );
    println!("{}", c.tally.line());
    if let Some(line) = c.link.check_line() {
        println!("{line}");
    }
}
