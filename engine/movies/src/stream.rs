//! A movie read as it plays: the header and index up front, then
//! each frame's packet from the file when its video or its audio is wanted, so a movie starts
//! at once and holds one packet in memory (`Movie` reads the whole file and decodes all the
//! audio first: MalMov12 is 117 MB). The decoders are `Movie`'s, so the frames and samples
//! are the same ones (`tests/stream.rs`).

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use crate::{AudioDecoder, Error, Frame, Header, VideoDecoder, yuv};

/// Read-ahead buffer size for sequential `.bik` streaming (256 KiB).
const STREAM_BUF_BYTES: usize = 256 * 1024;
/// Maximum raw frame packets retained between audio lookahead and video consumption
/// (~128 frames = >4 s at 30 fps, ~3-6 MB RAM) before falling back to direct seek.
const MAX_CACHED_PACKETS: usize = 128;

pub struct Stream {
    pub header: Header,
    file: BufReader<File>,
    file_len: u64,
    /// Current sequential byte offset of `file`, avoiding redundant `seek` syscalls.
    file_pos: u64,
    pub video: VideoDecoder,
    /// The next frame to decode.
    next: usize,
    scratch: Vec<u8>,
    /// Single-pass sequential packet cache: holds packets `[cache_start .. cache_start + cache.len())`
    /// whenever audio lookahead and video decode run at different positions so each packet is read
    /// from disk once sequentially instead of seeking backwards and reading every frame twice.
    cache_start: usize,
    cache: VecDeque<Vec<u8>>,
    /// Recycled packet buffers for zero steady-state heap allocations.
    pool: Vec<Vec<u8>>,
    audio: Option<AudioDecoder>,
    /// The next frame whose audio is to be decoded.
    audio_next: usize,
    audio_track: usize,
}

impl Stream {
    pub fn open(path: &Path) -> Result<Stream, String> {
        let name = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let raw_file = File::open(path).map_err(|e| name(&e))?;
        let file_len = raw_file.metadata().map_err(|e| name(&e))?.len();
        let mut file = BufReader::with_capacity(STREAM_BUF_BYTES, raw_file);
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
        Ok(Stream {
            header,
            file,
            file_len,
            file_pos: len as u64,
            video,
            next: 0,
            scratch: Vec::new(),
            cache_start: 0,
            cache: VecDeque::new(),
            pool: Vec::new(),
            audio: None,
            audio_next: 0,
            audio_track: 0,
        })
    }

    fn take_buf(&mut self, len: usize) -> Vec<u8> {
        let mut buf = self.pool.pop().unwrap_or_default();
        buf.resize(len, 0);
        buf
    }

    fn recycle_buf(&mut self, mut buf: Vec<u8>) {
        if self.pool.len() < MAX_CACHED_PACKETS {
            buf.clear();
            self.pool.push(buf);
        }
    }

    fn clear_cache(&mut self) {
        while let Some(buf) = self.cache.pop_front() {
            self.recycle_buf(buf);
        }
    }

    /// Reads frame `i`'s bytes from disk into `buf`, avoiding `seek` when already sequential.
    fn read_disk_into(&mut self, i: usize, buf: &mut Vec<u8>) -> Result<(), Error> {
        let e = *self.header.index.get(i).ok_or(Error::Corrupt(format!("no frame {i}")))?;
        let offset = e.offset as u64;
        let size = e.size as u64;
        if offset.checked_add(size).is_none_or(|end| end > self.file_len) {
            return Err(Error::Truncated("frame data"));
        }
        buf.resize(e.size as usize, 0);
        if self.file_pos != offset {
            self.file.seek(SeekFrom::Start(offset)).map_err(|_| Error::Truncated("frame data"))?;
            self.file_pos = offset;
        }
        self.file.read_exact(buf).map_err(|_| Error::Truncated("frame data"))?;
        self.file_pos += size;
        Ok(())
    }

    /// Drops packets from the front of the sequential cache that both video and audio have passed.
    fn prune_cache(&mut self) {
        let needed_from = if self.audio.is_some() { self.next.min(self.audio_next) } else { self.next };
        while !self.cache.is_empty() && self.cache_start < needed_from {
            if let Some(buf) = self.cache.pop_front() {
                self.recycle_buf(buf);
            }
            self.cache_start += 1;
        }
    }

    /// Ensures frame `i`'s raw packet bytes are loaded and returns them (serving from the
    /// single-pass sequential cache when already read ahead by the other consumer).
    fn fetch_packet(&mut self, i: usize) -> Result<Vec<u8>, Error> {
        // Fast hit: already buffered in the sequential cache.
        if !self.cache.is_empty() && i >= self.cache_start && i < self.cache_start + self.cache.len() {
            let offset = i - self.cache_start;
            let needed_from = if self.audio.is_some() { self.next.min(self.audio_next) } else { self.next };
            // If this consumer is now taking the front entry and the other already passed it,
            // move the Vec out directly with zero memcpy!
            if offset == 0 && self.cache_start < needed_from {
                self.cache_start += 1;
                if let Some(buf) = self.cache.pop_front() {
                    return Ok(buf);
                }
            }
            let src = &self.cache[offset];
            let mut copy = self.pool.pop().unwrap_or_default();
            copy.clear();
            copy.extend_from_slice(src);
            return Ok(copy);
        }

        // Cache miss: read sequentially from disk.
        let mut buf = self.take_buf(0);
        self.read_disk_into(i, &mut buf)?;

        // When audio and video are both active and the other consumer still needs frame `i`,
        // retain it in the bounded sequential cache so it is never read from disk twice.
        let other_needs = self.audio.is_some() && (i >= self.next || i >= self.audio_next);
        if other_needs {
            if self.cache.is_empty() {
                self.cache_start = i;
            }
            if i == self.cache_start + self.cache.len() && self.cache.len() < MAX_CACHED_PACKETS {
                let mut cached = self.pool.pop().unwrap_or_default();
                cached.clear();
                cached.extend_from_slice(&buf);
                self.cache.push_back(cached);
            }
        }
        Ok(buf)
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
        // Fast zero-copy path when audio is not active and cache is empty: read straight into scratch.
        if self.audio.is_none() && self.cache.is_empty() {
            let mut scratch = std::mem::take(&mut self.scratch);
            let res = self.read_disk_into(i, &mut scratch);
            if res.is_ok() {
                let dec_res = self.header.split(&scratch, i).and_then(|p| self.video.decode(p.video));
                self.scratch = scratch;
                dec_res?;
                return Ok(true);
            }
            self.scratch = scratch;
            return res.map(|()| true);
        }
        let buf = self.fetch_packet(i)?;
        let res = self.header.split(&buf, i).and_then(|p| self.video.decode(p.video));
        self.recycle_buf(buf);
        self.prune_cache();
        res?;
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
        self.clear_cache();
        self.cache_start = 0;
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
            let buf = self.fetch_packet(i)?;
            let packet = self.header.split(&buf, i);
            match packet {
                Ok(p) => {
                    let data = p.audio.get(self.audio_track).copied().unwrap_or(&[]);
                    if let Some(a) = &mut self.audio {
                        let _ = a.decode(data, out);
                    }
                    self.recycle_buf(buf);
                    self.prune_cache();
                }
                Err(e) => {
                    self.recycle_buf(buf);
                    self.prune_cache();
                    return Err(e);
                }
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

    #[test]
    fn sequential_packet_cache_stays_bounded_and_resets_on_rewind() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!("pr_seq_cache_bik_{}.bik", std::process::id()));
        let frames = 4u32;
        let start = (44 + 12 + (frames as usize + 1) * 4) as u32;
        let mut d = Vec::new();
        d.extend_from_slice(b"BIKi");
        let pkt = [0u8; 4]; // 0-byte audio track + empty video payload
        let total_size = start + frames * pkt.len() as u32;
        d.extend_from_slice(&(total_size - 8).to_le_bytes());
        d.extend_from_slice(&frames.to_le_bytes());
        d.extend_from_slice(&(pkt.len() as u32).to_le_bytes());
        d.extend_from_slice(&frames.to_le_bytes());
        for v in [16u32, 16, 30, 1, 0, 1] {
            d.extend_from_slice(&v.to_le_bytes());
        }
        d.extend_from_slice(&4096u32.to_le_bytes()); // max_decoded
        d.extend_from_slice(&48000u16.to_le_bytes()); // sample_rate
        d.extend_from_slice(&0x7000u16.to_le_bytes()); // 16-bit stereo DCT
        d.extend_from_slice(&0u32.to_le_bytes()); // track id
        for i in 0..=frames {
            let off = start + i * pkt.len() as u32;
            d.extend_from_slice(&(if i == 0 { off | 1 } else { off }).to_le_bytes());
        }
        for _ in 0..frames {
            d.extend_from_slice(&pkt);
        }
        std::fs::write(&path, &d).unwrap();
        let mut s = Stream::open(&path).expect("stream opens");
        s.open_audio(0).expect("audio track opens");
        let mut pcm = Vec::new();
        s.decode_audio_until(3, &mut pcm).expect("audio lookahead succeeds");
        assert_eq!(s.audio_position(), 3);
        assert_eq!(s.cache.len(), 3, "audio lookahead should populate single-pass packet cache");
        // Rewind clears the cache and resets both positions cleanly.
        s.rewind();
        assert_eq!((s.position(), s.audio_position(), s.cache.len()), (0, 0, 0));
        let _ = std::fs::remove_file(&path);
    }
}
