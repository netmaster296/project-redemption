//! The session logs' whole-frame sidecar (`netlogs/frames-<stamp>[-guest].bin`, written by the
//! DLL's netlog.rs with `netlog_full = on`; "Whole frames in the session
//! logs"). The TSV keeps 256 bytes of each frame; the sidecar keeps every frame whole, so a large
//! frame (a 5/1 GameObjUpdate, a save chunk, an area load) can be replayed against a decoder.
//!
//! This module is the format's one definition: the runtime writer uses `write_header` and
//! `write_frame`, tests and tools read with `Loaded::load` or `Reader`. tools/frames.py reads the
//! same layout.
//!
//! # Layout (little endian)
//!
//! text
//! header 8 bytes magic "K2FRAMES"
//! u32 version (1)
//! u32 0 (reserved)
//! frame u32 t_ms since the session log started (the TSV's t_ms column)
//! u8 kind (Kind: what the TSV's `kind` column says)
//! u8 origin (bit 0: ours, a BNX frame of the co-op; bit 1: received from the network)
//! u32 net layer (the TSV's net_layer column, a CNetLayer address, or 1 for the
//! co-op's TCP link)
//! u32 player
//! u32 flags (the SendMessageToPlayer flags; 0 for received frames)
//! u32 len
//! len bytes, whole
//!
//! A game that crashes leaves a file that ends inside a frame: the reader returns the frames
//! before it and reports `truncated`.

use std::io::{self, Read, Write};
use std::path::Path;

pub const MAGIC: &[u8; 8] = b"K2FRAMES";
pub const VERSION: u32 = 1;
pub const HEADER_LEN: usize = 16;
/// Bytes of a frame's fixed fields, before its payload.
pub const FRAME_HEAD_LEN: usize = 22;
/// The largest frame the format carries (a bigger one is a corrupt length, not a frame).
pub const MAX_FRAME_LEN: usize = 64 << 20;

/// `origin` bit: one of our own BNX* frames (the co-op's channel), not the game's.
pub const ORIGIN_OURS: u8 = 1;
/// `origin` bit: the frame arrived from the network (the TSV's REMOTE rows); clear: the game sent
/// it through CNetLayer::SendMessageToPlayer or we sent it to the other half.
pub const ORIGIN_RECEIVED: u8 = 2;

/// What a frame is, from its first bytes (netlog.rs's `classify`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Unknown = 0,
    /// "BN..": the connection handshake, or one of ours (see `ORIGIN_OURS`).
    Handshake = 1,
    /// 'P': server to player.
    S2c = 2,
    /// 'p': player to server.
    C2s = 3,
    S2admin = 4,
    Admin2s = 5,
}

impl Kind {
    pub fn of(data: &[u8]) -> Kind {
        match data.first() {
            Some(b'B') if data.get(1) == Some(&b'N') => Kind::Handshake,
            Some(b'P') => Kind::S2c,
            Some(b'p') => Kind::C2s,
            Some(b'S') => Kind::S2admin,
            Some(b's') => Kind::Admin2s,
            _ => Kind::Unknown,
        }
    }

    pub fn from_code(code: u8) -> Kind {
        match code {
            1 => Kind::Handshake,
            2 => Kind::S2c,
            3 => Kind::C2s,
            4 => Kind::S2admin,
            5 => Kind::Admin2s,
            _ => Kind::Unknown,
        }
    }

    /// The word the TSV's `kind` column uses.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Unknown => "unknown",
            Kind::Handshake => "handshake",
            Kind::S2c => "s2c",
            Kind::C2s => "c2s",
            Kind::S2admin => "s2admin",
            Kind::Admin2s => "admin2s",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub t_ms: u32,
    /// The raw kind code (`kind` for the enum; a newer writer's unknown code reads as Unknown).
    pub kind: u8,
    pub origin: u8,
    pub net_layer: u32,
    pub player: u32,
    pub flags: u32,
    pub bytes: Vec<u8>,
}

impl Frame {
    /// A frame as netlog sees it: the kind comes from the bytes.
    pub fn new(t_ms: u32, origin: u8, net_layer: u32, player: u32, flags: u32, bytes: Vec<u8>) -> Frame {
        Frame { t_ms, kind: Kind::of(&bytes) as u8, origin, net_layer, player, flags, bytes }
    }

    pub fn kind(&self) -> Kind {
        Kind::from_code(self.kind)
    }

    pub fn ours(&self) -> bool {
        self.origin & ORIGIN_OURS != 0
    }

    pub fn received(&self) -> bool {
        self.origin & ORIGIN_RECEIVED != 0
    }

    /// The message's major and minor type for the game's own messages ('P', 'p', 'S', 's' frames);
    /// none for handshakes, ours and anything short.
    pub fn major_minor(&self) -> Option<(u8, Option<u8>)> {
        match self.kind() {
            Kind::S2c | Kind::C2s | Kind::S2admin | Kind::Admin2s => {
                self.bytes.get(1).map(|&major| (major, self.bytes.get(2).copied()))
            }
            _ => None,
        }
    }
}

pub fn write_header(out: &mut impl Write) -> io::Result<()> {
    out.write_all(MAGIC)?;
    out.write_all(&VERSION.to_le_bytes())?;
    out.write_all(&0u32.to_le_bytes())
}

/// Writes one frame, whole (an error above MAX_FRAME_LEN, which the reader would refuse).
pub fn write_frame(out: &mut impl Write, frame: &Frame) -> io::Result<()> {
    if frame.bytes.len() > MAX_FRAME_LEN {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "frame longer than MAX_FRAME_LEN"));
    }
    let mut head = [0u8; FRAME_HEAD_LEN];
    head[0..4].copy_from_slice(&frame.t_ms.to_le_bytes());
    head[4] = frame.kind;
    head[5] = frame.origin;
    head[6..10].copy_from_slice(&frame.net_layer.to_le_bytes());
    head[10..14].copy_from_slice(&frame.player.to_le_bytes());
    head[14..18].copy_from_slice(&frame.flags.to_le_bytes());
    head[18..22].copy_from_slice(&(frame.bytes.len() as u32).to_le_bytes());
    out.write_all(&head)?;
    out.write_all(&frame.bytes)
}

/// Reads frames one by one. After the last whole frame `next` returns None; `truncated` then says
/// whether the file ended inside a frame.
pub struct Reader<R: Read> {
    input: R,
    truncated: bool,
    done: bool,
}

impl<R: Read> Reader<R> {
    /// Checks the header (magic and version).
    pub fn new(mut input: R) -> io::Result<Reader<R>> {
        let mut header = [0u8; HEADER_LEN];
        input.read_exact(&mut header).map_err(|e| bad(format!("no frames header: {e}")))?;
        if &header[0..8] != MAGIC {
            return Err(bad("not a frames file (bad magic)".into()));
        }
        let version = u32::from_le_bytes(header[8..12].try_into().unwrap());
        if version != VERSION {
            return Err(bad(format!("frames file version {version}, this reader knows {VERSION}")));
        }
        Ok(Reader { input, truncated: false, done: false })
    }

    /// The file ended inside a frame (the game died mid-write); the frames before it are good.
    pub fn truncated(&self) -> bool {
        self.truncated
    }
}

impl<R: Read> Iterator for Reader<R> {
    type Item = io::Result<Frame>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let mut head = [0u8; FRAME_HEAD_LEN];
        match read_full(&mut self.input, &mut head) {
            Ok(0) => {
                self.done = true;
                return None;
            }
            Ok(n) if n < FRAME_HEAD_LEN => {
                self.done = true;
                self.truncated = true;
                return None;
            }
            Ok(_) => {}
            Err(e) => {
                self.done = true;
                return Some(Err(e));
            }
        }
        let u32_at = |i: usize| u32::from_le_bytes(head[i..i + 4].try_into().unwrap());
        let len = u32_at(18) as usize;
        if len > MAX_FRAME_LEN {
            self.done = true;
            return Some(Err(bad(format!("frame length {len} is over {MAX_FRAME_LEN}: the file is corrupt"))));
        }
        let mut bytes = vec![0u8; len];
        match read_full(&mut self.input, &mut bytes) {
            Ok(n) if n < len => {
                self.done = true;
                self.truncated = true;
                return None;
            }
            Ok(_) => {}
            Err(e) => {
                self.done = true;
                return Some(Err(e));
            }
        }
        Some(Ok(Frame {
            t_ms: u32_at(0),
            kind: head[4],
            origin: head[5],
            net_layer: u32_at(6),
            player: u32_at(10),
            flags: u32_at(14),
            bytes,
        }))
    }
}

/// A whole file read into memory.
#[derive(Debug, Default)]
pub struct Loaded {
    pub frames: Vec<Frame>,
    pub truncated: bool,
}

impl Loaded {
    pub fn from_bytes(bytes: &[u8]) -> io::Result<Loaded> {
        let mut reader = Reader::new(bytes)?;
        let mut frames = Vec::new();
        for frame in reader.by_ref() {
            frames.push(frame?);
        }
        Ok(Loaded { frames, truncated: reader.truncated() })
    }

    /// For tests: `Loaded::load("<netlogs>/frames-<stamp>.bin")`.
    pub fn load(path: impl AsRef<Path>) -> io::Result<Loaded> {
        Loaded::from_bytes(&std::fs::read(path)?)
    }

    /// The game's own messages of one kind and major type, in order, as test data.
    pub fn of_major(&self, kind: Kind, major: u8) -> impl Iterator<Item = &Frame> {
        self.frames.iter().filter(move |f| f.kind() == kind && f.major_minor().is_some_and(|(m, _)| m == major))
    }
}

fn bad(why: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// Fills `buf` as far as the input goes; the count read (less than `buf.len` at the end).
fn read_full(input: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match input.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Frame> {
        let big: Vec<u8> = (0..70_000u32).map(|i| (i % 251) as u8).collect();
        let mut s2c = vec![b'P', 5, 1];
        s2c.extend(&big);
        vec![
            Frame::new(0, 0, 0x1234_5678, 0xffff_fff7, 4, s2c),
            Frame::new(5, ORIGIN_RECEIVED, 1, 1, 0, vec![b'p', 0x12, 0x0b, 9]),
            Frame::new(6, ORIGIN_OURS, 1, 2, 0, b"BNXK\x01".to_vec()),
            Frame::new(7, ORIGIN_OURS, 1, 2, 0, Vec::new()),
            Frame::new(9, 0, 7, 0, 0, b"BNCS".to_vec()),
        ]
    }

    fn encode(frames: &[Frame]) -> Vec<u8> {
        let mut out = Vec::new();
        write_header(&mut out).unwrap();
        for f in frames {
            write_frame(&mut out, f).unwrap();
        }
        out
    }

    #[test]
    fn round_trip_keeps_every_field_and_whole_frames() {
        let frames = sample();
        let loaded = Loaded::from_bytes(&encode(&frames)).unwrap();
        assert!(!loaded.truncated);
        assert_eq!(loaded.frames, frames);
        assert_eq!(loaded.frames[0].bytes.len(), 70_003);
        assert_eq!(loaded.frames[0].kind(), Kind::S2c);
        assert_eq!(loaded.frames[0].major_minor(), Some((5, Some(1))));
        assert_eq!(loaded.frames[1].kind(), Kind::C2s);
        assert!(loaded.frames[1].received() && !loaded.frames[1].ours());
        assert!(loaded.frames[2].ours());
        assert_eq!(loaded.frames[2].kind(), Kind::Handshake);
        assert_eq!(loaded.frames[2].major_minor(), None);
        assert_eq!(loaded.frames[3].kind(), Kind::Unknown);
        assert_eq!(loaded.of_major(Kind::S2c, 5).count(), 1);
    }

    #[test]
    fn fixed_layout() {
        let bytes = encode(&[Frame::new(0x0102_0304, 3, 0x0a0b_0c0d, 2, 0x10, vec![b'p', 1])]);
        assert_eq!(&bytes[..16], b"K2FRAMES\x01\0\0\0\0\0\0\0");
        assert_eq!(
            &bytes[16..],
            [4, 3, 2, 1, 3, 3, 0x0d, 0x0c, 0x0b, 0x0a, 2, 0, 0, 0, 0x10, 0, 0, 0, 2, 0, 0, 0, b'p', 1]
        );
    }

    #[test]
    fn a_file_cut_inside_a_frame_gives_the_frames_before_it() {
        let frames = sample();
        let whole = encode(&frames);
        let four = encode(&frames[..4]).len();
        // Inside the fifth frame's head, one byte short of its head, and one short of its payload.
        for cut in [four + 1, four + FRAME_HEAD_LEN - 1, whole.len() - 1] {
            let loaded = Loaded::from_bytes(&whole[..cut]).unwrap();
            assert!(loaded.truncated, "cut at {cut}");
            assert_eq!(loaded.frames.len(), 4, "cut at {cut}");
        }
        // A cut exactly between frames is not a truncation.
        let loaded = Loaded::from_bytes(&whole[..four]).unwrap();
        assert!(!loaded.truncated && loaded.frames.len() == 4);
        // A cut inside the payload of the first (large) frame leaves none.
        let loaded = Loaded::from_bytes(&whole[..HEADER_LEN + FRAME_HEAD_LEN + 10]).unwrap();
        assert!(loaded.truncated && loaded.frames.is_empty());
        // A header only is a valid empty file.
        let loaded = Loaded::from_bytes(&whole[..HEADER_LEN]).unwrap();
        assert!(!loaded.truncated && loaded.frames.is_empty());
    }

    /// The small file tools/test_frames.py reads: the same bytes from this writer and from the
    /// committed copy (FRAMELOG_WRITE_FIXTURE=1 rewrites it).
    #[test]
    fn the_committed_fixture_is_what_the_writer_makes() {
        let frames = vec![
            Frame::new(0, 0, 0x0123_4567, 0xffff_fff7, 4, vec![b'P', 5, 1, 0xaa, 0xbb]),
            Frame::new(250, ORIGIN_RECEIVED, 1, 1, 0, vec![b'p', 0x12, 0x0b]),
            Frame::new(251, ORIGIN_OURS, 1, 2, 0, b"BNXK\x01\x02".to_vec()),
            Frame::new(260, 0, 7, 0, 0, b"BNCS".to_vec()),
        ];
        let bytes = encode(&frames);
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/frames_sample.bin");
        if std::env::var_os("FRAMELOG_WRITE_FIXTURE").is_some() {
            std::fs::write(path, &bytes).unwrap();
        }
        assert_eq!(std::fs::read(path).unwrap(), bytes);
        assert_eq!(Loaded::load(path).unwrap().frames, frames);
    }

    #[test]
    fn bad_files_are_errors() {
        assert!(Loaded::from_bytes(b"").is_err());
        assert!(Loaded::from_bytes(b"K2FRAMEX\x01\0\0\0\0\0\0\0").is_err());
        assert!(Loaded::from_bytes(b"K2FRAMES\x02\0\0\0\0\0\0\0").is_err());
        let mut corrupt = encode(&[]);
        corrupt.extend([0u8; 18]);
        corrupt.extend(u32::MAX.to_le_bytes());
        assert!(Loaded::from_bytes(&corrupt).is_err());
        let too_long = Frame::new(0, 0, 0, 0, 0, vec![0; MAX_FRAME_LEN + 1]);
        assert!(write_frame(&mut Vec::new(), &too_long).is_err());
    }
}
