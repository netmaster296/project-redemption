//! BNXH: the preflight's hello (a guest's PC says what it runs: the engine, the runtime, the file lists and
//! the shared settings) and the host's verdict. Moved from legacy-hook's coop_preflight.rs, which
//! re-exports it and keeps what reads the files and compares.
//!
//! A frame is `BNXH`, a kind byte (1 hello, guest to host; 2 verdict, host to guest) and the body.
//! **The start is frozen**: tag, kind byte, then the hello's `protocol` byte never change layout
//! `decode` returns `DecodeError::Protocol` before reading any other field, so every build can read
//! the refusal text. A new hello layout is a new kind byte under the same start. The hello's
//! `decode` therefore does not refuse bytes after the hello.
//!
//! **Ids**: none.

use super::PROTOCOL;
use super::codec::{DecodeError, Reader};

pub const TAG: &[u8] = b"BNXH";
pub const KIND_HELLO: u8 = 1;
pub const KIND_VERDICT: u8 = 2;
pub const MAX_KEYS: usize = 1024;
pub const MAX_TEXT: usize = 2000;

/// A SHA-256.
pub type Digest = [u8; 32];

/// A folder's files as the preflight sees them: how many, and a hash of the names and sizes (the
/// DLL makes them from the install's folders).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct FileSet {
    pub count: u32,
    pub digest: Digest,
}

/// What one PC says about itself.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Hello {
    pub protocol: u8,
    pub exe_size: u32,
    pub exe: Digest,
    pub dll_size: u32,
    pub dll: Digest,
    pub override_files: FileSet,
    pub modules: FileSet,
    pub core: FileSet,
    /// `name=value;name=value`, the settings both sides must share.
    pub keys: String,
}

/// A frame of the preflight.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Frame {
    Hello(Hello),
    Verdict { ok: bool, text: String },
}

pub fn encode_hello(hello: &Hello) -> Vec<u8> {
    let mut f = TAG.to_vec();
    f.push(KIND_HELLO);
    f.push(hello.protocol);
    f.extend_from_slice(&hello.exe_size.to_le_bytes());
    f.extend_from_slice(&hello.exe);
    f.extend_from_slice(&hello.dll_size.to_le_bytes());
    f.extend_from_slice(&hello.dll);
    for set in [&hello.override_files, &hello.modules, &hello.core] {
        f.extend_from_slice(&set.count.to_le_bytes());
        f.extend_from_slice(&set.digest);
    }
    let mut key_end = hello.keys.len().min(MAX_KEYS);
    while !hello.keys.is_char_boundary(key_end) {
        key_end -= 1;
    }
    let keys = &hello.keys.as_bytes()[..key_end];
    f.extend_from_slice(&(keys.len() as u16).to_le_bytes());
    f.extend_from_slice(keys);
    f
}

pub fn encode_verdict(ok: bool, text: &str) -> Vec<u8> {
    let mut end = text.len().min(MAX_TEXT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let text = &text.as_bytes()[..end];
    let mut f = TAG.to_vec();
    f.push(KIND_VERDICT);
    f.push(u8::from(ok));
    f.extend_from_slice(&(text.len() as u16).to_le_bytes());
    f.extend_from_slice(text);
    f
}

fn digest(r: &mut Reader) -> Result<Digest, DecodeError> {
    let mut d = [0u8; 32];
    d.copy_from_slice(r.take(32)?);
    Ok(d)
}

fn set(r: &mut Reader) -> Result<FileSet, DecodeError> {
    Ok(FileSet { count: r.u32()?, digest: digest(r)? })
}

pub fn decode(frame: &[u8]) -> Result<Frame, DecodeError> {
    let Some(body) = frame.strip_prefix(TAG) else { return Err(DecodeError::NotOurs) };
    let mut r = Reader(body);
    match r.u8()? {
        KIND_HELLO => {
            let protocol = r.u8()?;
            if protocol != PROTOCOL {
                return Err(DecodeError::Protocol(protocol));
            }
            let exe_size = r.u32()?;
            let exe = digest(&mut r)?;
            let dll_size = r.u32()?;
            let dll = digest(&mut r)?;
            let (override_files, modules, core) = (set(&mut r)?, set(&mut r)?, set(&mut r)?);
            let len = r.u16()? as usize;
            if len > MAX_KEYS {
                return Err(DecodeError::Short);
            }
            let keys = String::from_utf8_lossy(r.take(len)?).into_owned();
            Ok(Frame::Hello(Hello { protocol, exe_size, exe, dll_size, dll, override_files, modules, core, keys }))
        }
        KIND_VERDICT => {
            let ok = r.u8()? != 0;
            let len = r.u16()? as usize;
            if len > MAX_TEXT {
                return Err(DecodeError::Short);
            }
            let text = String::from_utf8_lossy(r.take(len)?).into_owned();
            r.finish()?;
            Ok(Frame::Verdict { ok, text })
        }
        other => Err(DecodeError::Kind(other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(n: u8) -> Digest {
        std::array::from_fn(|i| n.wrapping_add(i as u8))
    }

    fn hello() -> Hello {
        Hello {
            protocol: PROTOCOL,
            exe_size: 1_234_567,
            exe: digest(1),
            dll_size: 89_000,
            dll: digest(2),
            override_files: FileSet { count: 3, digest: digest(3) },
            modules: FileSet { count: 140, digest: digest(4) },
            core: FileSet { count: 3, digest: digest(5) },
            keys: "coop_pause=on;coop_talk=off".to_string(),
        }
    }

    #[test]
    fn frames_round_trip_and_every_cut_is_an_error() {
        let bytes = encode_hello(&hello());
        assert_eq!(&bytes[..6], &[b'B', b'N', b'X', b'H', KIND_HELLO, PROTOCOL]);
        assert_eq!(decode(&bytes), Ok(Frame::Hello(hello())));
        for cut in 0..bytes.len() {
            assert!(decode(&bytes[..cut]).is_err(), "hello cut at {cut}");
        }
        let verdict = encode_verdict(false, "The host refused this join: test");
        assert_eq!(decode(&verdict), Ok(Frame::Verdict { ok: false, text: "The host refused this join: test".into() }));
        for cut in 0..verdict.len() {
            assert!(decode(&verdict[..cut]).is_err(), "verdict cut at {cut}");
        }
    }

    #[test]
    fn foreign_unknown_and_other_protocol_frames() {
        assert_eq!(decode(b"BNXL1234"), Err(DecodeError::NotOurs));
        assert_eq!(decode(b"BNXH\x09"), Err(DecodeError::Kind(9)));
        let mut other = encode_hello(&hello());
        other[5] = PROTOCOL.wrapping_add(5);
        // The protocol is read first: the rest of the frame can be anything.
        assert_eq!(decode(&other), Err(DecodeError::Protocol(PROTOCOL.wrapping_add(5))));
        assert_eq!(decode(&other[..6]), Err(DecodeError::Protocol(PROTOCOL.wrapping_add(5))));
        // A key list over its cap is refused.
        let mut long = hello();
        long.keys = "k".repeat(MAX_KEYS + 1);
        let mut bytes = encode_hello(&long);
        assert!(decode(&bytes).is_ok(), "the encoder cuts the keys at the cap");
        let at = bytes.len() - MAX_KEYS - 2;
        bytes[at..at + 2].copy_from_slice(&((MAX_KEYS as u16) + 1).to_le_bytes());
        bytes.push(b'k');
        assert_eq!(decode(&bytes), Err(DecodeError::Short));
    }

    #[test]
    fn a_long_verdict_is_cut_at_a_character() {
        let long = "\u{e9}".repeat(MAX_TEXT);
        let Ok(Frame::Verdict { text, .. }) = decode(&encode_verdict(false, &long)) else { panic!("verdict") };
        assert!(text.len() <= MAX_TEXT);
        assert!(text.chars().all(|c| c == '\u{e9}'));
    }
}
