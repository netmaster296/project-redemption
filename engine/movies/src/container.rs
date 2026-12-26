//! The .bik container: a 44-byte header, the audio tracks' descriptions, a frame index, then the
//! frames. Each frame is one packet: for every audio track a 32-bit size and that many bytes of
//! audio (none when the size is 0), then the video data to the end of the packet.
//!
//! ```text
//! 0x00 "BIK" + revision ('i' in every KOTOR II movie)
//! 0x04 file size - 8
//! 0x08 frames
//! 0x0c largest frame packet, bytes
//! 0x10 frames again
//! 0x14 width, 0x18 height
//! 0x1c frame rate numerator, 0x20 denominator
//! 0x24 video flags (0x00100000 an alpha plane, 0x00020000 greyscale)
//! 0x28 audio tracks N
//! N x u32 the largest decoded audio packet, bytes
//! N x (u16 sample rate, u16 flags: 0x4000 16-bit, 0x2000 stereo, 0x1000 DCT, else RDFT)
//! N x u32 track id
//! frames + 1 x u32 frame offsets from the start of the file (bit 0: a key frame); the
//! last is the end of the last frame
//! ```

use std::fmt;

pub const FLAG_ALPHA: u32 = 0x0010_0000;
pub const FLAG_GRAY: u32 = 0x0002_0000;

pub const AUDIO_16BITS: u16 = 0x4000;
pub const AUDIO_STEREO: u16 = 0x2000;
pub const AUDIO_DCT: u16 = 0x1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not "BIK" (Bink 2 is "KB2").
    NotBink,
    Truncated(&'static str),
    Unsupported(String),
    Corrupt(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::NotBink => write!(f, "not a Bink 1 file"),
            Error::Truncated(what) => write!(f, "truncated: {what}"),
            Error::Unsupported(what) => write!(f, "unsupported: {what}"),
            Error::Corrupt(what) => write!(f, "corrupt: {what}"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioTrack {
    pub id: u32,
    pub sample_rate: u32,
    pub flags: u16,
    /// The largest decoded packet, bytes (the header's own figure).
    pub max_decoded: u32,
}

impl AudioTrack {
    pub fn channels(&self) -> u16 {
        if self.flags & AUDIO_STEREO != 0 { 2 } else { 1 }
    }

    pub fn dct(&self) -> bool {
        self.flags & AUDIO_DCT != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameEntry {
    pub offset: u32,
    pub size: u32,
    pub keyframe: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub revision: u8,
    pub file_size: u32,
    pub frames: u32,
    pub largest_frame: u32,
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub video_flags: u32,
    pub audio: Vec<AudioTrack>,
    pub index: Vec<FrameEntry>,
}

/// One frame's packet split up: each audio track's data (empty when the frame has none for it)
/// and the video data.
#[derive(Clone, Debug)]
pub struct Packet<'a> {
    pub audio: Vec<&'a [u8]>,
    pub video: &'a [u8],
}

fn u32_at(data: &[u8], at: usize, what: &'static str) -> Result<u32, Error> {
    data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or(Error::Truncated(what))
}

fn u16_at(data: &[u8], at: usize, what: &'static str) -> Result<u16, Error> {
    data.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).ok_or(Error::Truncated(what))
}

impl Header {
    /// The header and frame index (`data` needs to hold at least that much of the file).
    pub fn parse(data: &[u8]) -> Result<Header, Error> {
        if data.len() < 4 || &data[..3] != b"BIK" {
            return Err(Error::NotBink);
        }
        let revision = data[3];
        if !(b'b'..=b'k').contains(&revision) {
            return Err(Error::Unsupported(format!("Bink revision '{}'", revision as char)));
        }
        if revision == b'b' {
            return Err(Error::Unsupported("Bink revision 'b' (its own bundle layout)".into()));
        }
        let file_size = u32_at(data, 4, "header")?.wrapping_add(8);
        let frames = u32_at(data, 8, "header")?;
        let largest_frame = u32_at(data, 12, "header")?;
        let width = u32_at(data, 20, "header")?;
        let height = u32_at(data, 24, "header")?;
        let fps_num = u32_at(data, 28, "header")?;
        let fps_den = u32_at(data, 32, "header")?;
        let video_flags = u32_at(data, 36, "header")?;
        let tracks = u32_at(data, 40, "header")?;
        if frames == 0 || frames > 1_000_000 {
            return Err(Error::Corrupt(format!("{frames} frames")));
        }
        if width == 0 || height == 0 || width > 7680 || height > 4800 {
            return Err(Error::Corrupt(format!("{width}x{height}")));
        }
        if fps_num == 0 || fps_den == 0 {
            return Err(Error::Corrupt(format!("frame rate {fps_num}/{fps_den}")));
        }
        if tracks > 256 {
            return Err(Error::Corrupt(format!("{tracks} audio tracks")));
        }
        let mut at: usize = 44;
        // Revision 'k' has one more (unknown) field.
        if revision == b'k' {
            at += 4;
        }
        let n = tracks as usize;
        let needed = at
            .checked_add(n.saturating_mul(12))
            .and_then(|v| v.checked_add((frames as usize).saturating_add(1).saturating_mul(4)))
            .ok_or_else(|| Error::Corrupt("header size overflow".into()))?;
        if data.len() < needed {
            return Err(Error::Truncated("frame index"));
        }
        let mut audio = Vec::with_capacity(n);
        for t in 0..n {
            let max_decoded = u32_at(data, at + t * 4, "audio track sizes")?;
            let sample_rate = u16_at(data, at + n * 4 + t * 4, "audio track formats")? as u32;
            let flags = u16_at(data, at + n * 4 + t * 4 + 2, "audio track formats")?;
            let id = u32_at(data, at + n * 8 + t * 4, "audio track ids")?;
            audio.push(AudioTrack { id, sample_rate, flags, max_decoded });
        }
        at += n * 12;
        let mut index = Vec::with_capacity(frames as usize);
        let mut next = u32_at(data, at, "frame index")?;
        for i in 0..frames as usize {
            let pos = next;
            // The last frame ends where the file does (the index's last entry says so too).
            next = if i + 1 == frames as usize { file_size } else { u32_at(data, at + (i + 1) * 4, "frame index")? };
            let (start, end) = (pos & !1, next & !1);
            if end <= start {
                return Err(Error::Corrupt(format!("frame {i}: offsets {start:#x}..{end:#x}")));
            }
            index.push(FrameEntry { offset: start, size: end - start, keyframe: pos & 1 != 0 });
        }
        Ok(Header { revision, file_size, frames, largest_frame, width, height, fps_num, fps_den, video_flags, audio, index })
    }

    /// Frames a second.
    pub fn fps(&self) -> f64 {
        self.fps_num as f64 / self.fps_den as f64
    }

    pub fn duration(&self) -> f64 {
        self.frames as f64 / self.fps()
    }

    pub fn has_alpha(&self) -> bool {
        self.video_flags & FLAG_ALPHA != 0
    }

    pub fn gray(&self) -> bool {
        self.video_flags & FLAG_GRAY != 0
    }

    /// The bytes of frame `i` in `file` (the whole file's contents).
    pub fn frame_data<'a>(&self, file: &'a [u8], i: usize) -> Result<&'a [u8], Error> {
        let e = self.index.get(i).ok_or(Error::Corrupt(format!("no frame {i}")))?;
        let start = e.offset as usize;
        let end = start.checked_add(e.size as usize).ok_or(Error::Truncated("frame data"))?;
        file.get(start..end).ok_or(Error::Truncated("frame data"))
    }

    /// Frame `i`'s packet split into the audio tracks' parts and the video part.
    pub fn packet<'a>(&self, file: &'a [u8], i: usize) -> Result<Packet<'a>, Error> {
        self.split(self.frame_data(file, i)?, i)
    }

    /// Frame `i`'s bytes (as `frame_data` gives them) split into the audio tracks' parts and
    /// the video part.
    pub fn split<'a>(&self, frame: &'a [u8], i: usize) -> Result<Packet<'a>, Error> {
        let mut rest = frame;
        let mut audio = Vec::with_capacity(self.audio.len());
        for _ in &self.audio {
            let size = u32_at(rest, 0, "audio packet size")? as usize;
            if size > rest.len() - 4 {
                return Err(Error::Corrupt(format!("frame {i}: audio packet of {size} bytes in {} left", rest.len() - 4)));
            }
            audio.push(&rest[4..4 + size]);
            rest = &rest[4 + size..];
        }
        Ok(Packet { audio, video: rest })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(tracks: &[(u16, u16)], frames: &[u32], file_size: u32) -> Vec<u8> {
        let mut d = Vec::new();
        d.extend_from_slice(b"BIKi");
        d.extend_from_slice(&(file_size - 8).to_le_bytes());
        d.extend_from_slice(&(frames.len() as u32 - 1).to_le_bytes());
        d.extend_from_slice(&100u32.to_le_bytes());
        d.extend_from_slice(&(frames.len() as u32 - 1).to_le_bytes());
        for v in [32u32, 16, 30, 1, 0, tracks.len() as u32] {
            d.extend_from_slice(&v.to_le_bytes());
        }
        for _ in tracks {
            d.extend_from_slice(&4096u32.to_le_bytes());
        }
        for &(rate, flags) in tracks {
            d.extend_from_slice(&rate.to_le_bytes());
            d.extend_from_slice(&flags.to_le_bytes());
        }
        for t in 0..tracks.len() as u32 {
            d.extend_from_slice(&t.to_le_bytes());
        }
        for &f in frames {
            d.extend_from_slice(&f.to_le_bytes());
        }
        d
    }

    #[test]
    fn parses_the_header_tracks_and_index() {
        let start = 44 + 12 + 3 * 4;
        let mut d = header(&[(48000, 0x7000)], &[start as u32 | 1, start as u32 + 20, start as u32 + 32], start as u32 + 32);
        // Frame 0: 8 bytes of audio, 8 of video; frame 1: no audio, 8 of video.
        d.extend_from_slice(&8u32.to_le_bytes());
        d.extend_from_slice(&[1; 8]);
        d.extend_from_slice(&[2; 8]);
        d.extend_from_slice(&0u32.to_le_bytes());
        d.extend_from_slice(&[3; 8]);
        let h = Header::parse(&d).unwrap();
        assert_eq!((h.revision, h.frames, h.width, h.height), (b'i', 2, 32, 16));
        assert_eq!(h.audio, vec![AudioTrack { id: 0, sample_rate: 48000, flags: 0x7000, max_decoded: 4096 }]);
        assert!(h.audio[0].dct() && h.audio[0].channels() == 2);
        assert_eq!(h.index[0], FrameEntry { offset: start as u32, size: 20, keyframe: true });
        assert_eq!(h.index[1], FrameEntry { offset: start as u32 + 20, size: 12, keyframe: false });
        let p = h.packet(&d, 0).unwrap();
        assert_eq!((p.audio, p.video), (vec![&[1u8; 8][..]], &[2u8; 8][..]));
        let p = h.packet(&d, 1).unwrap();
        assert_eq!((p.audio, p.video), (vec![&[][..]], &[3u8; 8][..]));
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        assert_eq!(Header::parse(b"KB2a\0\0\0\0"), Err(Error::NotBink));
        let mut d = header(&[], &[100, 90, 300], 200);
        assert!(matches!(Header::parse(&d), Err(Error::Corrupt(_))));
        d[3] = b'b';
        assert!(matches!(Header::parse(&d), Err(Error::Unsupported(_))));
    }
}
