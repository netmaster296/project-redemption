//! A movie read as it plays: the header and index up front, then
//! each frame's packet from the file when its video or its audio is wanted, so a movie starts
//! at once and holds one packet in memory (`Movie` reads the whole file and decodes all the
//! audio first: MalMov12 is 117 MB). The decoders are `Movie`'s, so the frames and samples
//! are the same ones (`tests/stream.rs`).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::{AudioDecoder, Error, Frame, Header, VideoDecoder, yuv};

pub struct Stream {
    pub header: Header,
    file: File,
    file_len: u64,
    pub video: VideoDecoder,
    /// The next frame to decode.
    next: usize,
    scratch: Vec<u8>,
    audio: Option<AudioDecoder>,
    /// The next frame whose audio is to be decoded.
    audio_next: usize,
    audio_track: usize,
}

impl Stream {
    pub fn open(path: &Path) -> Result<Stream, String> {
        let name = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let mut file = File::open(path).map_err(|e| name(&e))?;
        let file_len = file.metadata().map_err(|e| name(&e))?.len();
        // The base header is 44 bytes (48 for revision 'k'); 44 bytes tell us revision, tracks and frames.
        let mut head = vec![0u8; 44];
        file.read_exact(&mut head).map_err(|e| name(&e))?;
        if &head[..3] != b"BIK" {
            return Err(name(&Error::NotBink));
        }
        let base = if head[3] == b'k' { 48usize } else { 44usize };
        let le = |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize;
        let (frames, tracks) = (le(&head, 8), le(&head, 40));
        if frames == 0 || frames > 1_000_000 || tracks > 256 {
            return Err(name(&"not a Bink 1 header"));
        }
        let len = base
            .checked_add(tracks.saturating_mul(12))
            .and_then(|v| v.checked_add(frames.saturating_add(1).saturating_mul(4)))
            .ok_or_else(|| name(&"Bink header length overflow"))?;
        if (len as u64) > file_len {
            return Err(name(&Error::Truncated("frame index")));
        }
        head.resize(len, 0);
        file.read_exact(&mut head[44..]).map_err(|e| name(&e))?;
        let header = Header::parse(&head).map_err(|e| name(&e))?;
        let video = VideoDecoder::new(&header).map_err(|e| name(&e))?;
        Ok(Stream { header, file, file_len, video, next: 0, scratch: Vec::new(), audio: None, audio_next: 0, audio_track: 0 })
    }

    /// Frame `i`'s bytes into the scratch buffer.
    fn read(&mut self, i: usize) -> Result<(), Error> {
        let e = *self.header.index.get(i).ok_or(Error::Corrupt(format!("no frame {i}")))?;
        if (e.offset as u64).checked_add(e.size as u64).is_none_or(|end| end > self.file_len) {
            return Err(Error::Truncated("frame data"));
        }
        self.scratch.resize(e.size as usize, 0);
        self.file.seek(SeekFrom::Start(e.offset as u64)).map_err(|_| Error::Truncated("frame data"))?;
        self.file.read_exact(&mut self.scratch).map_err(|_| Error::Truncated("frame data"))
    }

    pub fn position(&self) -> usize {
        self.next
    }

    /// Decodes the next frame (false at the end), as `Movie::next_frame`.
    pub fn next_frame(&mut self) -> Result<bool, Error> {
        if self.next >= self.header.frames as usize {
            return Ok(false);
        }
        let i = self.next;
        self.next += 1;
        self.read(i)?;
        let packet = self.header.split(&self.scratch, i)?;
        self.video.decode(packet.video)?;
        Ok(true)
    }

    pub fn frame(&self) -> &Frame {
        self.video.frame()
    }

    pub fn rgba(&self, out: &mut Vec<u8>) {
        yuv::to_rgba(self.video.frame(), out);
    }

    /// Back to the start: video and audio.
    pub fn rewind(&mut self) {
        self.next = 0;
        self.video.reset();
        self.audio_next = 0;
        if let Some(a) = &mut self.audio {
            a.reset();
        }
    }

    /// Starts decoding audio track `track` (the packets from the first frame on).
    pub fn open_audio(&mut self, track: usize) -> Result<&AudioDecoder, Error> {
        let t = self.header.audio.get(track).ok_or_else(|| Error::Corrupt(format!("no audio track {track}")))?;
        let decoder = AudioDecoder::new(t)?;
        self.audio_track = track;
        self.audio_next = 0;
        Ok(&*self.audio.insert(decoder))
    }

    pub fn audio(&self) -> Option<&AudioDecoder> {
        self.audio.as_ref()
    }

    /// Frames of audio decoded so far.
    pub fn audio_position(&self) -> usize {
        self.audio_next
    }

    /// Decodes the audio packets of the frames up to (not including) `frame`, appending the
    /// samples (interleaved, -1..1) to `out`. A packet that fails keeps the blocks before it
    /// (counted in the decoder's stats), as `Movie::decode_audio` does.
    pub fn decode_audio_until(&mut self, frame: usize, out: &mut Vec<f32>) -> Result<(), Error> {
        let end = frame.min(self.header.frames as usize);
        while self.audio_next < end {
            let i = self.audio_next;
            self.audio_next += 1;
            self.read(i)?;
            let packet = self.header.split(&self.scratch, i)?;
            let data = packet.audio.get(self.audio_track).copied().unwrap_or(&[]);
            if let Some(a) = &mut self.audio {
                let _ = a.decode(data, out);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_bik_i(frame0_end: u32, payload: &[u8]) -> Vec<u8> {
        let start = 44 + 2 * 4; // 1 frame => 2 index entries = 52 bytes
        let mut d = Vec::new();
        d.extend_from_slice(b"BIKi");
        d.extend_from_slice(&frame0_end.wrapping_sub(8).to_le_bytes());
        d.extend_from_slice(&1u32.to_le_bytes()); // frames
        d.extend_from_slice(&(frame0_end.saturating_sub(start as u32)).to_le_bytes());
        d.extend_from_slice(&1u32.to_le_bytes());
        for v in [16u32, 16, 30, 1, 0, 0] {
            d.extend_from_slice(&v.to_le_bytes());
        }
        d.extend_from_slice(&((start as u32) | 1).to_le_bytes());
        d.extend_from_slice(&frame0_end.to_le_bytes());
        d.extend_from_slice(payload);
        d
    }

    #[test]
    fn open_handles_tiny_rev_i_without_4_byte_overread_and_rejects_oom_frame_size() {
        let dir = std::env::temp_dir();
        // Tiny valid 1-frame rev-'i' file (only 2 bytes past the 52-byte header+index: 54 bytes < 56).
        let tiny = dir.join(format!("pr_tiny_bik_{}.bik", std::process::id()));
        std::fs::write(&tiny, minimal_bik_i(54, &[0u8; 2])).unwrap();
        let s = Stream::open(&tiny).expect("tiny rev-'i' header must open without 4-byte over-read");
        assert_eq!(s.header.frames, 1);
        let _ = std::fs::remove_file(&tiny);

        // 52-byte file claiming a 3 GiB frame size: Stream::read must return Truncated without allocating 3 GiB.
        let bomb = dir.join(format!("pr_oom_bik_{}.bik", std::process::id()));
        std::fs::write(&bomb, minimal_bik_i(3u32 << 30, &[])).unwrap();
        let mut s = Stream::open(&bomb).expect("header opens");
        assert_eq!(s.next_frame(), Err(Error::Truncated("frame data")));
        let _ = std::fs::remove_file(&bomb);
    }
}
