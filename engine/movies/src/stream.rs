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
        // The header: 44 bytes say how many tracks and frames, which say how much more.
        let mut head = vec![0u8; 48];
        file.read_exact(&mut head).map_err(|e| name(&e))?;
        let le = |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize;
        let (frames, tracks) = (le(&head, 8), le(&head, 40));
        if frames == 0 || frames > 1_000_000 || tracks > 256 {
            return Err(name(&"not a Bink 1 header"));
        }
        let len = 48 + tracks * 12 + (frames + 1) * 4;
        head.resize(len, 0);
        file.seek(SeekFrom::Start(48)).map_err(|e| name(&e))?;
        file.read_exact(&mut head[48..]).map_err(|e| name(&e))?;
        let header = Header::parse(&head).map_err(|e| name(&e))?;
        let video = VideoDecoder::new(&header).map_err(|e| name(&e))?;
        Ok(Stream { header, file, video, next: 0, scratch: Vec::new(), audio: None, audio_next: 0, audio_track: 0 })
    }

    /// Frame `i`'s bytes into the scratch buffer.
    fn read(&mut self, i: usize) -> Result<(), Error> {
        let e = *self.header.index.get(i).ok_or(Error::Corrupt(format!("no frame {i}")))?;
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
