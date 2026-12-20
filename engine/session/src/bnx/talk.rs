//! BNXT (the host shows a guest's player a conversation) and BNXV (a guest's skip of a line):
//! pure frames, moved from legacy-hook's coop_talk.rs, which re-exports them.
//!
//! A BNXT frame is the tag, a sub-kind byte ('S' start, 'E' entry, 'R' replies, 'C' a choice
//! shown, 'X' end, 'V' the votes so far, 'H' the initiator decides now) and its body, little-endian
//! throughout.
//!
//! **Ids**: the conversation's `owner` in every sub-kind (and BNXV's) is the key the host's server
//! holds it by, a **server** id. The ids a guest's GUI is driven with are **client** ids (server
//! id | 0x80000000, the same on both machines): `Entry::head`, `Entry::ids`, `Replies::client_owner`
//! `Row::ids` and `Chosen::speaker`. `Start::you`, the votes' first members and `Initiator::initiator`
//! are players ([`PlayerId`](tsl_net::ids::PlayerId)s), not objects.

use super::codec::DecodeError;

pub const TAG: &[u8; 4] = b"BNXT";
/// Caps on what a frame may carry (more is a broken frame, not a conversation).
pub const MAX_ROWS: usize = 64;
pub const MAX_PARTICIPANTS: usize = 64;
pub const MAX_TEXT: usize = 0xffff;

#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn new(kind: u8) -> Writer {
        let mut w = Writer(TAG.to_vec());
        w.0.push(kind);
        w
    }
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn text(&mut self, t: &[u8]) {
        let t = &t[..t.len().min(MAX_TEXT)];
        self.u16(t.len() as u16);
        self.0.extend_from_slice(t);
    }
    fn participants(&mut self, ids: &[u32], anims: &[u16]) {
        let n = ids.len().min(anims.len()).min(MAX_PARTICIPANTS);
        self.u16(n as u16);
        ids[..n].iter().for_each(|&v| self.u32(v));
        anims[..n].iter().for_each(|&v| self.u16(v));
    }
    /// (player, link) pairs: a u16 count, then the pairs.
    fn pairs(&mut self, pairs: &[(u32, u32)]) {
        let pairs = &pairs[..pairs.len().min(MAX_PARTICIPANTS)];
        self.u16(pairs.len() as u16);
        pairs.iter().for_each(|&(a, b)| {
            self.u32(a);
            self.u32(b);
        });
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        if self.0.len() < n {
            return None;
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Some(head)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn words<const N: usize>(&mut self) -> Option<[u32; N]> {
        let mut out = [0; N];
        for v in &mut out {
            *v = self.u32()?;
        }
        Some(out)
    }
    fn text(&mut self) -> Option<Vec<u8>> {
        let n = self.u16()? as usize;
        self.take(n).map(<[u8]>::to_vec)
    }
    fn participants(&mut self) -> Option<(Vec<u32>, Vec<u16>)> {
        let n = self.u16()? as usize;
        if n > MAX_PARTICIPANTS {
            return None;
        }
        let ids = (0..n).map(|_| self.u32()).collect::<Option<Vec<_>>>()?;
        let anims = (0..n).map(|_| self.u16()).collect::<Option<Vec<_>>>()?;
        Some((ids, anims))
    }
    fn pairs(&mut self) -> Option<Vec<(u32, u32)>> {
        let n = self.u16()? as usize;
        if n > MAX_PARTICIPANTS {
            return None;
        }
        (0..n).map(|_| Some((self.u32()?, self.u32()?))).collect()
    }
}

/// 'S': a conversation the guest is in has started.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Start {
    pub owner: u32,
    pub initiator: u32,
    /// The guest's own player id on the host.
    pub you: u32,
    pub animated_cut: u32,
    pub old_hit_check: u32,
    pub computer: u32,
    pub name: Vec<u8>,
    /// 1: `coop_votes` on the host: the guest's choices are votes even when it didn't start it.
    pub voting: u8,
}

/// 'E': arguments after the player id (args 1-22), the text and the
/// participants read out of their pointers, with the dialogue's owner and the entry's index.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Entry {
    pub owner: u32,
    pub entry: u32,
    /// The owner, speaker, listener and PC speaker (client ids), the language.
    pub head: [u32; 5],
    pub text: Vec<u8>,
    pub ids: Vec<u32>,
    pub anims: Vec<u16>,
    /// The camera angle, camera id, camera and target heights, the wait flags, the camera
    /// animation (u16), field of view, video effect, fade type (byte).
    pub camera: [u32; 9],
    /// The fade colour (three floats' bits).
    pub color: [u32; 3],
    /// The fade's two times and the "voiced / camera" flag.
    pub tail: [u32; 3],
}

/// One row of reply arrays.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Row {
    pub text: Vec<u8>,
    /// Args 4-10, 12, 13, 16, 17 (arg 4 is the reply's link index).
    pub cols: [u32; 11],
    /// Arg 11 (u16), arg 14 (byte), arg 15 (a vector).
    pub short: u16,
    pub byte: u8,
    pub vector: [u32; 3],
    /// Args 21-23: the participants.
    pub ids: Vec<u32>,
    pub anims: Vec<u16>,
}

impl Row {
    /// The reply's link (arg 4, what the GUI's dialog panel answers GetReplyIndex with).
    pub fn link(&self) -> u32 {
        self.cols[0]
    }
}

/// 'R': arguments: the owner (client id) and language, the live and greyed
/// counts, the current entry, "ended", and the rows.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Replies {
    pub owner: u32,
    pub client_owner: u32,
    pub language: u32,
    pub active: u32,
    pub inactive: u32,
    pub entry: u32,
    pub ended: u32,
    pub rows: Vec<Row>,
}

/// 'C': HandleDialogReplyChosen's arguments.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Chosen {
    pub owner: u32,
    pub link: u32,
    pub entry: u32,
    pub speaker: u32,
    pub language: u32,
    pub ended: u32,
    pub text: Vec<u8>,
    /// How it was decided (`vote::Reason::code`; 0: no vote, the initiator's own pick) and the
    /// votes then, (player, link).
    pub reason: u8,
    pub votes: Vec<(u32, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Frame {
    Start(Start),
    Entry(Entry),
    Replies(Replies),
    Chosen(Chosen),
    End { owner: u32 },
    /// 'V': the votes on `entry`'s list so far, (player, link).
    Votes { owner: u32, entry: u32, votes: Vec<(u32, u32)> },
    /// 'H': `initiator` decides now (the one who started it left).
    Initiator { owner: u32, initiator: u32 },
}

impl Frame {
    /// A BNXT frame; an error for anything broken (never a panic: it comes off the network).
    pub fn decode(frame: &[u8]) -> Result<Frame, DecodeError> {
        if !frame.starts_with(TAG) {
            return Err(DecodeError::NotOurs);
        }
        Frame::decode_option(frame).ok_or(DecodeError::Invalid("a malformed BNXT"))
    }

    pub fn encode(&self) -> Vec<u8> {
        match self {
            Frame::Start(s) => {
                let mut w = Writer::new(b'S');
                [s.owner, s.initiator, s.you, s.animated_cut, s.old_hit_check, s.computer].iter().for_each(|&v| w.u32(v));
                w.text(&s.name);
                w.u8(s.voting);
                w.0
            }
            Frame::Entry(e) => {
                let mut w = Writer::new(b'E');
                w.u32(e.owner);
                w.u32(e.entry);
                e.head.iter().for_each(|&v| w.u32(v));
                w.text(&e.text);
                w.participants(&e.ids, &e.anims);
                e.camera.iter().chain(&e.color).chain(&e.tail).for_each(|&v| w.u32(v));
                w.0
            }
            Frame::Replies(r) => {
                let mut w = Writer::new(b'R');
                [r.owner, r.client_owner, r.language, r.active, r.inactive, r.entry, r.ended].iter().for_each(|&v| w.u32(v));
                let rows = &r.rows[..r.rows.len().min(MAX_ROWS)];
                w.u16(rows.len() as u16);
                for row in rows {
                    w.text(&row.text);
                    row.cols.iter().for_each(|&v| w.u32(v));
                    w.u16(row.short);
                    w.u8(row.byte);
                    row.vector.iter().for_each(|&v| w.u32(v));
                    w.participants(&row.ids, &row.anims);
                }
                w.0
            }
            Frame::Chosen(c) => {
                let mut w = Writer::new(b'C');
                [c.owner, c.link, c.entry, c.speaker, c.language, c.ended].iter().for_each(|&v| w.u32(v));
                w.text(&c.text);
                w.u8(c.reason);
                w.pairs(&c.votes);
                w.0
            }
            Frame::End { owner } => {
                let mut w = Writer::new(b'X');
                w.u32(*owner);
                w.0
            }
            Frame::Votes { owner, entry, votes } => {
                let mut w = Writer::new(b'V');
                w.u32(*owner);
                w.u32(*entry);
                w.pairs(votes);
                w.0
            }
            Frame::Initiator { owner, initiator } => {
                let mut w = Writer::new(b'H');
                w.u32(*owner);
                w.u32(*initiator);
                w.0
            }
        }
    }

    fn decode_option(frame: &[u8]) -> Option<Frame> {
        let mut r = Reader(frame.strip_prefix(b"BNXT")?);
        let frame = match r.u8()? {
            b'S' => {
                let [owner, initiator, you, animated_cut, old_hit_check, computer] = r.words()?;
                Frame::Start(Start { owner, initiator, you, animated_cut, old_hit_check, computer, name: r.text()?, voting: r.u8()? })
            }
            b'E' => {
                let (owner, entry, head, text) = (r.u32()?, r.u32()?, r.words()?, r.text()?);
                let (ids, anims) = r.participants()?;
                Frame::Entry(Entry { owner, entry, head, text, ids, anims, camera: r.words()?, color: r.words()?, tail: r.words()? })
            }
            b'R' => {
                let [owner, client_owner, language, active, inactive, entry, ended] = r.words()?;
                let n = r.u16()? as usize;
                if n > MAX_ROWS {
                    return None;
                }
                let mut rows = Vec::with_capacity(n);
                for _ in 0..n {
                    let (text, cols, short, byte, vector) = (r.text()?, r.words()?, r.u16()?, r.u8()?, r.words()?);
                    let (ids, anims) = r.participants()?;
                    rows.push(Row { text, cols, short, byte, vector, ids, anims });
                }
                Frame::Replies(Replies { owner, client_owner, language, active, inactive, entry, ended, rows })
            }
            b'C' => {
                let [owner, link, entry, speaker, language, ended] = r.words()?;
                Frame::Chosen(Chosen { owner, link, entry, speaker, language, ended, text: r.text()?, reason: r.u8()?, votes: r.pairs()? })
            }
            b'X' => Frame::End { owner: r.u32()? },
            b'V' => Frame::Votes { owner: r.u32()?, entry: r.u32()?, votes: r.pairs()? },
            b'H' => Frame::Initiator { owner: r.u32()?, initiator: r.u32()? },
            _ => return None,
        };
        r.0.is_empty().then_some(frame)
    }
}

/// BNXV (guest to host): skip the current line of the conversation `owner` owns. `owner` is a
/// **server** id: the key the host's conversations are kept by.
pub fn skip_frame(owner: u32) -> Vec<u8> {
    let mut f = b"BNXV".to_vec();
    f.extend_from_slice(&owner.to_le_bytes());
    f
}

pub fn decode_skip(frame: &[u8]) -> Result<u32, DecodeError> {
    let body = frame.strip_prefix(b"BNXV").ok_or(DecodeError::NotOurs)?;
    match body {
        [a, b, c, d] => Ok(u32::from_le_bytes([*a, *b, *c, *d])),
        _ if body.len() < 4 => Err(DecodeError::Short),
        _ => Err(DecodeError::Trailing),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry() -> Entry {
        Entry {
            owner: 0x1234,
            entry: 7,
            head: [0x8000_1234, 0x8000_0010, 0x7f00_0000, 0x8000_0002, 1],
            text: b"Hello there, <FullName>.".to_vec(),
            ids: vec![0x8000_0010, 0x8000_0002],
            anims: vec![3, 10_045],
            camera: [6, 0xffff_ffff, 0x3f80_0000, 0, 2, 12, 0xbf80_0000, 0xffff_ffff, 1],
            color: [0, 0x3f80_0000, 0],
            tail: [0, 0x3f80_0000, 1],
        }
    }

    fn sample_replies() -> Replies {
        let row = |i: u32| Row {
            text: format!("Reply {i}").into_bytes(),
            cols: [i, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
            short: 11,
            byte: 4,
            vector: [1, 2, 3],
            ids: (0..i).map(|k| 0x8000_0000 | k).collect(),
            anims: (0..i as u16).collect(),
        };
        Replies { owner: 0x1234, client_owner: 0x8000_1234, language: 0, active: 2, inactive: 1, entry: 3, ended: 0, rows: (0..3).map(row).collect() }
    }

    #[test]
    fn frames_round_trip() {
        let frames = [
            Frame::Start(Start { owner: 1, initiator: 2, you: 2, animated_cut: 0, old_hit_check: 1, computer: 0, name: b"atton001".to_vec(), voting: 1 }),
            Frame::Entry(sample_entry()),
            Frame::Replies(sample_replies()),
            Frame::Chosen(Chosen { owner: 1, link: u32::MAX, entry: 4, speaker: 0x8000_0002, language: 0, ended: 1, text: Vec::new(), reason: 0, votes: Vec::new() }),
            Frame::Chosen(Chosen { owner: 1, link: 2, entry: 4, speaker: 0x8000_0002, language: 0, ended: 0, text: b"Yes.".to_vec(), reason: 2, votes: vec![(0, 2), (2, 2)] }),
            Frame::End { owner: 0x1234 },
            Frame::Votes { owner: 0xc, entry: 33, votes: vec![(0, 3), (1, u32::MAX)] },
            Frame::Votes { owner: 0xc, entry: 33, votes: Vec::new() },
            Frame::Initiator { owner: 0xc, initiator: 0 },
        ];
        for f in frames {
            let bytes = f.encode();
            assert!(bytes.starts_with(b"BNXT"));
            assert_eq!(Frame::decode(&bytes), Ok(f.clone()));
            // Every cut of a frame is refused, never a panic.
            for cut in 0..bytes.len() {
                assert!(Frame::decode(&bytes[..cut]).is_err(), "{f:?} cut at {cut}");
            }
            let mut longer = bytes.clone();
            longer.push(0);
            assert!(Frame::decode(&longer).is_err());
        }
        assert!(Frame::decode(b"BNXTZ").is_err());
        assert_eq!(Frame::decode(b"BNXU"), Err(DecodeError::NotOurs));
        assert_eq!(decode_skip(&skip_frame(0x55)), Ok(0x55));
        assert_eq!(decode_skip(b"BNXV\x01"), Err(DecodeError::Short));
        assert_eq!(decode_skip(b"BNXV\x01\0\0\0\0"), Err(DecodeError::Trailing));
    }

    #[test]
    fn garbage_frames_never_panic() {
        // A cheap fuzz: every byte flipped in a long frame decodes or is refused.
        let bytes = Frame::Replies(sample_replies()).encode();
        for i in 4..bytes.len() {
            for v in [0u8, 0xff, 0x41] {
                let mut b = bytes.clone();
                b[i] = v;
                let _ = Frame::decode(&b);
            }
        }
    }
}
