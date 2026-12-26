//! BNXW frames: a guest's store (moved to tsl-session from legacy-hook's coop_store/wire.rs
//! which re-exports it). Pure data: encoding, decoding with a cap on
//! every count, nothing that touches the game.
//!
//! A frame is `BNXW`, an op byte, then the body (little-endian throughout):
//!
//! Host to guest:
//! - `O` open: the store's id, the guest's creature (the pc argument OpenStore was called with)
//! then the store's [`Contents`].
//! - `S` snapshot: the contents alone, after a request has been done (or refused), so the guest's
//! copy of the store agrees with the host's.
//! - `R` result: the request's number, a [`Refusal`] byte (0: done), the party's credits after it.
//!
//! Guest to host:
//! - `B` buy and `L` sell: a request number (the guest's own counter, echoed in the result), the
//! store's id, the item's id (a store's item to buy, a party item to sell).
//! - `A` ready: the store's id; the guest took the `O` (its `coop_store` is on and the contents are
//! put right) and will show the screen. A host that gets no `A` within a few seconds opens the
//! store on its own screen instead.
//! - `C` closed: the store's id; the guest has left the screen (or could not show it).
//! - `D` digest: a hash and a line of text of the guest's replica of the party's credits
//! inventory and its character's slots (the inventory test, `coop_test = inventory`): the host
//! compares it with its own.

use super::inventory::{ItemRecord, append_items, take_items};

pub const TAG: &[u8; 4] = b"BNXW";

/// Caps: a frame claiming more is refused whole.
pub const MAX_IDS: usize = 4096;
pub const MAX_TEXT: usize = 512;

/// Why the host did not do a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Refusal {
    Done = 0,
    /// The store does not exist on the host.
    NoStore = 1,
    /// The host never opened that store for this guest.
    NotOpen = 2,
    /// The item is not the store's (a buy) or the party's (a sell), or is gone.
    NoItem = 3,
    /// The party's credits do not cover it.
    Credits = 4,
    /// A plot item cannot be sold; nor can the store deal the way it was asked (a store that only
    /// sells takes nothing, one that only buys has nothing to sell: CSWSStore ).
    Refused = 5,
    /// The game's own function did not take the item.
    Failed = 6,
}

impl Refusal {
    pub fn from_byte(b: u8) -> Option<Refusal> {
        Some(match b {
            0 => Refusal::Done,
            1 => Refusal::NoStore,
            2 => Refusal::NotOpen,
            3 => Refusal::NoItem,
            4 => Refusal::Credits,
            5 => Refusal::Refused,
            6 => Refusal::Failed,
            _ => return None,
        })
    }

    /// What the host's log says.
    pub fn text(self) -> &'static str {
        match self {
            Refusal::Done => "done",
            Refusal::NoStore => "no such store on the host",
            Refusal::NotOpen => "that store is not open for this guest",
            Refusal::NoItem => "no such item there",
            Refusal::Credits => "the party's credits do not cover it",
            Refusal::Refused => "the store does not deal in that (a plot item, or the store only buys or only sells)",
            Refusal::Failed => "the game did not take it",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Contents {
    pub store: u32,
    /// The party's credits when the frame was made.
    pub gold: i32,
    pub prices: [i32; 4],
    /// CSWSStore.
    pub kind: u8,
    /// The ids of the store's repository, in its order.
    pub ids: Vec<u32>,
    pub items: Vec<ItemRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Frame {
    Open { pc: u32, contents: Contents },
    Snapshot(Contents),
    Result { seq: u32, refusal: Refusal, gold: i32 },
    Buy { seq: u32, store: u32, item: u32 },
    Sell { seq: u32, store: u32, item: u32 },
    Ready { store: u32 },
    Closed { store: u32 },
    Digest { hash: u32, text: String },
}

fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put_contents(out: &mut Vec<u8>, c: &Contents) {
    put_u32(out, c.store);
    put_i32(out, c.gold);
    c.prices.iter().for_each(|&p| put_i32(out, p));
    out.push(c.kind);
    let n = c.ids.len().min(MAX_IDS);
    put_u16(out, n as u16);
    c.ids[..n].iter().for_each(|&id| put_u32(out, id));
    append_items(out, &c.items);
}

pub fn encode(frame: &Frame) -> Vec<u8> {
    let mut out = TAG.to_vec();
    match frame {
        Frame::Open { pc, contents } => {
            out.push(b'O');
            put_u32(&mut out, *pc);
            put_contents(&mut out, contents);
        }
        Frame::Snapshot(contents) => {
            out.push(b'S');
            put_contents(&mut out, contents);
        }
        Frame::Result { seq, refusal, gold } => {
            out.push(b'R');
            put_u32(&mut out, *seq);
            out.push(*refusal as u8);
            put_i32(&mut out, *gold);
        }
        Frame::Buy { seq, store, item } | Frame::Sell { seq, store, item } => {
            out.push(if matches!(frame, Frame::Buy { .. }) { b'B' } else { b'L' });
            put_u32(&mut out, *seq);
            put_u32(&mut out, *store);
            put_u32(&mut out, *item);
        }
        Frame::Ready { store } => {
            out.push(b'A');
            put_u32(&mut out, *store);
        }
        Frame::Closed { store } => {
            out.push(b'C');
            put_u32(&mut out, *store);
        }
        Frame::Digest { hash, text } => {
            out.push(b'D');
            put_u32(&mut out, *hash);
            let mut end = text.len().min(MAX_TEXT);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            let text = &text.as_bytes()[..end];
            put_u16(&mut out, text.len() as u16);
            out.extend_from_slice(text);
        }
    }
    out
}

struct In<'a>(&'a [u8]);

impl In<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        if self.0.len() < n {
            return None;
        }
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        Some(head)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
}

fn take_contents(i: &mut In) -> Option<Contents> {
    let store = i.u32()?;
    let gold = i.i32()?;
    let mut prices = [0; 4];
    for p in &mut prices {
        *p = i.i32()?;
    }
    let kind = i.u8()?;
    let n = i.u16()? as usize;
    if n > MAX_IDS {
        return None;
    }
    let ids = (0..n).map(|_| i.u32()).collect::<Option<Vec<_>>>()?;
    let items = take_items(&mut i.0)?;
    Some(Contents { store, gold, prices, kind, ids, items })
}

/// A BNXW frame, or None for anything malformed (the wrong tag or op, a count over its cap, short
/// or trailing bytes).
pub fn decode(frame: &[u8]) -> Option<Frame> {
    let mut i = In(frame);
    if i.take(4)? != TAG {
        return None;
    }
    let decoded = match i.u8()? {
        b'O' => Frame::Open { pc: i.u32()?, contents: take_contents(&mut i)? },
        b'S' => Frame::Snapshot(take_contents(&mut i)?),
        b'R' => Frame::Result { seq: i.u32()?, refusal: Refusal::from_byte(i.u8()?)?, gold: i.i32()? },
        b'B' => Frame::Buy { seq: i.u32()?, store: i.u32()?, item: i.u32()? },
        b'L' => Frame::Sell { seq: i.u32()?, store: i.u32()?, item: i.u32()? },
        b'A' => Frame::Ready { store: i.u32()? },
        b'C' => Frame::Closed { store: i.u32()? },
        b'D' => {
            let hash = i.u32()?;
            let n = i.u16()? as usize;
            if n > MAX_TEXT {
                return None;
            }
            Frame::Digest { hash, text: String::from_utf8_lossy(i.take(n)?).into_owned() }
        }
        _ => return None,
    };
    i.0.is_empty().then_some(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u32) -> ItemRecord {
        ItemRecord { id, possessor: 0x77, base: 12, stack: 3, tag: b"g_i_medeqpt01".to_vec(), active: 1, properties: vec![9; 0x1c], ..Default::default() }
    }

    fn contents() -> Contents {
        Contents { store: 0x7a, gold: 4888, prices: [25, 100, 0, 10], kind: 3, ids: vec![0x90, 0x91], items: vec![item(0x90), item(0x91)] }
    }

    #[test]
    fn every_frame_round_trips() {
        let frames = [
            Frame::Open { pc: 0x2ff, contents: contents() },
            Frame::Snapshot(contents()),
            Frame::Snapshot(Contents { store: 5, ..Default::default() }),
            Frame::Result { seq: 7, refusal: Refusal::Credits, gold: -1 },
            Frame::Buy { seq: 1, store: 0x7a, item: 0x90 },
            Frame::Sell { seq: 2, store: 0x7a, item: 0x1b5 },
            Frame::Ready { store: 0x7a },
            Frame::Closed { store: 0x7a },
            Frame::Digest { hash: 0xdead_beef, text: "gold 4888, 12 items".into() },
        ];
        for f in frames {
            let bytes = encode(&f);
            assert_eq!(&bytes[..4], TAG);
            assert_eq!(decode(&bytes), Some(f.clone()), "{f:?}");
        }
    }

    #[test]
    fn the_ops_are_the_letters_the_registry_and_docs_name() {
        assert_eq!(encode(&Frame::Buy { seq: 0, store: 0, item: 0 })[4], b'B');
        assert_eq!(encode(&Frame::Sell { seq: 0, store: 0, item: 0 })[4], b'L');
        assert_eq!(encode(&Frame::Ready { store: 0 })[4], b'A');
        assert_eq!(encode(&Frame::Closed { store: 0 })[4], b'C');
        assert_eq!(encode(&Frame::Snapshot(Contents::default()))[4], b'S');
        assert_eq!(encode(&Frame::Open { pc: 0, contents: Contents::default() })[4], b'O');
        assert_eq!(encode(&Frame::Result { seq: 0, refusal: Refusal::Done, gold: 0 })[4], b'R');
        assert_eq!(&crate::bnx::BnxKind::Store.tag(), TAG);
    }

    #[test]
    fn malformed_frames_are_refused() {
        for f in [Frame::Open { pc: 1, contents: contents() }, Frame::Buy { seq: 1, store: 2, item: 3 }, Frame::Ready { store: 4 }, Frame::Digest { hash: 1, text: "x".into() }] {
            let bytes = encode(&f);
            for cut in 0..bytes.len() {
                assert_eq!(decode(&bytes[..cut]), None, "{f:?} cut at {cut}");
            }
            let mut trailing = bytes.clone();
            trailing.push(0);
            assert_eq!(decode(&trailing), None, "{f:?} with a trailing byte");
        }
        assert_eq!(decode(b"BNXW"), None);
        assert_eq!(decode(b"BNXWz\0\0\0\0"), None, "an unknown op");
        assert_eq!(decode(b"BNXI\x01"), None, "another kind's tag");
        // An unknown refusal byte.
        let mut r = encode(&Frame::Result { seq: 1, refusal: Refusal::Done, gold: 0 });
        r[9] = 99;
        assert_eq!(decode(&r), None);
    }

    #[test]
    fn a_count_over_its_cap_is_refused() {
        let mut bytes = encode(&Frame::Snapshot(Contents { store: 1, ..Default::default() }));
        // store u32, gold i32, four prices, kind u8: the id count is at 5 + 4 + 4 + 16 + 1.
        let at = 5 + 4 + 4 + 16 + 1;
        bytes[at] = 0xff;
        bytes[at + 1] = 0xff;
        assert_eq!(decode(&bytes), None);
        // A digest text longer than the cap.
        let mut d = encode(&Frame::Digest { hash: 0, text: String::new() });
        let n = d.len();
        d[n - 2] = 0xff;
        d[n - 1] = 0xff;
        assert_eq!(decode(&d), None);
    }

    #[test]
    fn a_long_digest_text_is_cut_not_wrapped() {
        let long = "x".repeat(MAX_TEXT + 100);
        let Some(Frame::Digest { text, .. }) = decode(&encode(&Frame::Digest { hash: 1, text: long })) else { panic!() };
        assert_eq!(text.len(), MAX_TEXT);
    }

    #[test]
    fn refusals_round_trip_their_bytes() {
        for b in 0..=6u8 {
            let r = Refusal::from_byte(b).unwrap();
            assert_eq!(r as u8, b);
            assert!(!r.text().is_empty());
        }
        assert_eq!(Refusal::from_byte(7), None);
    }
}
