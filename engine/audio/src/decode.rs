//! KOTOR II's sound files and their decoding to 16-bit PCM.
//!
//! What the install holds:
//! - **RIFF WAVE, PCM**: sounds.bif's 2,255 sounds (16-bit, 22050 or 44100 Hz), override/'s and
//! a few StreamVoice files. KOTOR I adds 8-bit PCM and IMA ADPCM (format 0x11).
//! - **A WAVE header in front of MP3 data** (`WaveMp3`): StreamMusic's and StreamVoice's.wav
//! files. The header is 58 bytes: RIFF size 50, a PCM "fmt " chunk (1 channel, 22050 Hz, 8 bits)
//! an empty "fact" chunk and a "data" chunk of size 0; the MP3 frames follow it.
//! CExoStreamingSoundSourceInternal::InitializeSource finds them the same way: a
//! file that starts with "RIFF" and is longer than RIFF size + 8 has MP3 data from there on.
//! - **470 bytes of MPEG frames in front of a RIFF WAVE file** (`PrefixedWave`): every StreamSounds
//! file and ten of sounds.bif's. The prefix is three MPEG-2 layer III frames (a LAME info frame
//! 0xFFF360C4: 48 kbit/s, 22050 Hz, mono) of 156 + 157 + 157 bytes; the WAVE file (PCM) after it
//! is the sound.
//! - **BMU** ("BMU V1.0" and MP3 frames), which CResWave::OnResourceService also
//! takes; none in the PC installs.
//! - **Plain MP3** (an optional ID3v2 tag, then frames): StreamVoice's and StreamMusic's.mp3
//! files, which the streaming player tries before.wav (restype 8, then 4). One of them is a
//! RIFF WAVE with format 0x55 (MPEG layer 3).
//!
//! WAV, PCM and ADPCM are read here; MP3 frames go to symphonia's pure-Rust layer III decoder
//! (the game hands them to Miles' mssmp3.asi).

use std::fmt;
use std::io::Cursor;
use std::ops::Range;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::MediaSourceStream;
use symphonia::default::codecs::MpaDecoder;
use symphonia::default::formats::MpaReader;

/// Where the MP3 frames start in front of the StreamSounds WAVE files: three MPEG frames.
pub const PREFIX_LEN: usize = 470;

pub const FORMAT_PCM: u16 = 1;
pub const FORMAT_MS_ADPCM: u16 = 2;
pub const FORMAT_IMA_ADPCM: u16 = 0x11;
pub const FORMAT_MPEG_LAYER3: u16 = 0x55;

#[derive(Debug)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

fn bad(msg: impl Into<String>) -> Error {
    Error(msg.into())
}

pub type Result<T> = std::result::Result<T, Error>;

/// How the file wraps its sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Container {
    /// A RIFF WAVE file.
    Wave,
    /// A RIFF WAVE header (data size 0) with MP3 data after it: StreamMusic, StreamVoice.
    WaveMp3,
    /// PREFIX_LEN bytes of MPEG frames, then a RIFF WAVE file: StreamSounds.
    PrefixedWave,
    /// MPEG audio frames, maybe behind an ID3v2 tag.
    Mp3,
    /// "BMU V1.0" and MP3 frames: CResWave::OnResourceService hands what follows the
    /// 8 bytes to AIL_decompress_ASI as ".mp3". None in the PC installs.
    Bmu,
}

impl Container {
    pub fn describe(self) -> &'static str {
        match self {
            Container::Wave => "RIFF WAVE",
            Container::WaveMp3 => "MP3 behind a WAVE header",
            Container::PrefixedWave => "RIFF WAVE behind 470 bytes of MPEG frames",
            Container::Mp3 => "MP3",
            Container::Bmu => "BMU (MP3 behind \"BMU V1.0\")",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Codec {
    /// Linear PCM, 8-bit unsigned or 16-bit signed.
    Pcm,
    ImaAdpcm,
    MsAdpcm,
    Mp3,
}

/// A WAVE "fmt " chunk (WAVEFORMATEX).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Format {
    pub tag: u16,
    pub channels: u16,
    pub rate: u32,
    pub bytes_per_second: u32,
    pub block_align: u16,
    pub bits: u16,
    /// The bytes after the first 16 (cbSize and the codec's own fields).
    pub extra: Vec<u8>,
}

/// What a sound file is, without decoding it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub container: Container,
    pub codec: Codec,
    /// Where the RIFF file starts (PREFIX_LEN behind the prefix), if there is one.
    pub riff_at: Option<usize>,
    /// The WAVE header's format (for WaveMp3: the header's, not the MP3's).
    pub format: Option<Format>,
    /// The sound's bytes: the "data" chunk (clipped to the file), or the MP3 frames.
    pub data: Range<usize>,
    /// The data chunk's stated size, where it differs from what the file holds.
    pub stated_data_len: Option<u32>,
}

impl Info {
    pub fn game_length_ms(&self) -> Option<u32> {
        let f = self.format.as_ref()?;
        if self.container == Container::WaveMp3 || f.channels == 0 || f.rate == 0 || f.bits == 0 {
            return None;
        }
        let len = self.stated_data_len.unwrap_or((self.data.end - self.data.start) as u32);
        Some(game_length(len, f.channels as u32, f.rate, f.bits as u32))
    }
}

/// Play's length from AIL_WAV_info's data length, channels, rate and bits (`Info::game_length_ms`): the
/// product's `fistp` (a 64-bit integer, its low 32 bits kept) of an infinite or NaN value, or one past the
/// 64-bit range, is the integer indefinite, whose low 32 bits are 0.
pub fn game_length(data_len: u32, channels: u32, rate: u32, bits: u32) -> u32 {
    let per_channel = data_len / channels.max(1);
    let rate_bits = rate.wrapping_mul(bits);
    let ms = (per_channel as f64 * 1000.0) * (8.0 / rate_bits as f64);
    if ms.is_finite() && ms < 9.223_372_036_854_776e18 { ms as u64 as u32 } else { 0 }
}

/// Decoded sound: interleaved 16-bit samples.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pcm {
    pub rate: u32,
    pub channels: u16,
    pub samples: Vec<i16>,
    /// MP3 frames the decoder rejected (skipped, as a player would).
    pub bad_frames: u32,
}

impl Pcm {
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1) as usize
    }

    pub fn duration_ms(&self) -> u32 {
        if self.rate == 0 {
            return 0;
        }
        (self.frames() as u64 * 1000 / self.rate as u64) as u32
    }
}

fn u16_at(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

/// An MPEG audio frame header's sync bits (11 set bits) and a valid layer.
fn mpeg_sync(d: &[u8], at: usize) -> bool {
    matches!(d.get(at..at + 2), Some([0xff, b]) if b & 0xe0 == 0xe0 && b & 0x06 != 0)
}

/// The size of an ID3v2 tag at the start, if there is one.
fn id3_len(d: &[u8]) -> Option<usize> {
    if d.get(..3)? != b"ID3" {
        return None;
    }
    let size = d.get(6..10)?.iter().fold(0usize, |s, b| (s << 7) | (b & 0x7f) as usize);
    let footer = if d.get(5)? & 0x10 != 0 { 10 } else { 0 };
    10usize.checked_add(size)?.checked_add(footer)
}

/// What a sound file is (no decoding).
pub fn probe(d: &[u8]) -> Result<Info> {
    if d.starts_with(b"RIFF") {
        return probe_riff(d, 0, Container::Wave);
    }
    if mpeg_sync(d, 0) && d.get(PREFIX_LEN..PREFIX_LEN + 4) == Some(b"RIFF") {
        return probe_riff(d, PREFIX_LEN, Container::PrefixedWave);
    }
    if d.starts_with(b"BMU V1.0") {
        return Ok(Info { container: Container::Bmu, codec: Codec::Mp3, riff_at: None, format: None, data: 8..d.len(), stated_data_len: None });
    }
    if let Some(len) = id3_len(d) {
        return Ok(Info { container: Container::Mp3, codec: Codec::Mp3, riff_at: None, format: None, data: len.min(d.len())..d.len(), stated_data_len: None });
    }
    if mpeg_sync(d, 0) {
        return Ok(Info { container: Container::Mp3, codec: Codec::Mp3, riff_at: None, format: None, data: 0..d.len(), stated_data_len: None });
    }
    Err(bad(format!("not a sound file (starts {:02x?})", &d[..d.len().min(4)])))
}

fn probe_riff(d: &[u8], at: usize, container: Container) -> Result<Info> {
    if d.get(at + 8..at + 12) != Some(b"WAVE") {
        return Err(bad("RIFF file but not WAVE"));
    }
    let riff_size = u32_at(d, at + 4).ok_or_else(|| bad("short RIFF header"))?;
    let mut p = at + 12;
    let mut format: Option<Format> = None;
    while p.checked_add(8).is_some_and(|e| e <= d.len()) {
        let id = &d[p..p + 4];
        let size = u32_at(d, p + 4).unwrap_or(0) as usize;
        let body = p + 8;
        if id == b"fmt " {
            let get16 = |o: usize| body.checked_add(o).and_then(|off| u16_at(d, off)).ok_or_else(|| bad("short fmt chunk"));
            let get32 = |o: usize| body.checked_add(o).and_then(|off| u32_at(d, off)).ok_or_else(|| bad("short fmt chunk"));
            let end = body.saturating_add(size).min(d.len());
            format = Some(Format {
                tag: get16(0)?,
                channels: get16(2)?,
                rate: get32(4)?,
                bytes_per_second: get32(8)?,
                block_align: get16(12)?,
                bits: get16(14)?,
                extra: body.checked_add(16).and_then(|s| d.get(s..end)).map(<[u8]>::to_vec).unwrap_or_default(),
            });
        } else if id == b"data" {
            let f = format.ok_or_else(|| bad("WAVE data before its fmt chunk"))?;
            // A WAVE header with nothing in its data chunk and MP3 frames after it (the game's
            // test: the file runs past RIFF size + 8).
            let behind = (riff_size as usize).checked_add(8).and_then(|v| v.checked_add(at));
            if size == 0 && d.len() > body && (behind.is_some_and(|b| b < d.len()) || mpeg_sync(d, body)) {
                let start = match behind {
                    Some(b) if b < d.len() && b >= body => b,
                    _ => body,
                };
                return Ok(Info { container: Container::WaveMp3, codec: Codec::Mp3, riff_at: Some(at), format: Some(f), data: start..d.len(), stated_data_len: None });
            }
            let codec = match f.tag {
                FORMAT_PCM if matches!(f.bits, 8 | 16) => Codec::Pcm,
                FORMAT_IMA_ADPCM if f.bits == 4 => Codec::ImaAdpcm,
                FORMAT_MS_ADPCM if f.bits == 4 => Codec::MsAdpcm,
                FORMAT_MPEG_LAYER3 => Codec::Mp3,
                tag => return Err(bad(format!("WAVE format {tag:#x} with {} bits isn't one the game's files use", f.bits))),
            };
            if f.channels == 0 || f.rate == 0 {
                return Err(bad("WAVE format with no channels or rate"));
            }
            let end = body.saturating_add(size).min(d.len());
            let stated = (end - body != size).then_some(size as u32);
            return Ok(Info { container, codec, riff_at: Some(at), format: Some(f), data: body..end, stated_data_len: stated });
        }
        p = body.saturating_add(size).saturating_add(size & 1);
    }
    Err(bad("WAVE file without a data chunk"))
}

/// Decodes a sound file of any of the kinds `probe` knows.
pub fn decode(d: &[u8]) -> Result<Pcm> {
    let info = probe(d)?;
    decode_info(d, &info)
}

pub fn decode_info(d: &[u8], info: &Info) -> Result<Pcm> {
    let data = &d[info.data.clone()];
    match (info.codec, &info.format) {
        (Codec::Mp3, _) => mp3(data),
        (Codec::Pcm, Some(f)) => Ok(pcm(data, f)),
        (Codec::ImaAdpcm, Some(f)) => ima_adpcm(data, f, ImaExpansion::ShiftAdd),
        (Codec::MsAdpcm, Some(f)) => ms_adpcm(data, f),
        _ => Err(bad("no format")),
    }
}

fn pcm(data: &[u8], f: &Format) -> Pcm {
    let channels = f.channels;
    let mut samples: Vec<i16> = match f.bits {
        8 => data.iter().map(|&b| ((b as i16) - 128) << 8).collect(),
        _ => data.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c)).collect(),
    };
    // Whole frames only.
    samples.truncate(samples.len() / channels as usize * channels as usize);
    Pcm { rate: f.rate, channels, samples, bad_frames: 0 }
}

const IMA_STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190,
    209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499,
    2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350,
    22385, 24623, 27086, 29794, 32767,
];
const IMA_INDEX: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];

/// How an IMA nibble becomes a difference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImaExpansion {
    /// The IMA reference's shifts and adds (step/8 + step/4 + step/2 + step, each truncated):
    /// what decode uses.
    ShiftAdd,
    /// ((2 * magnitude + 1) * step) >> 3, as symphonia and ffmpeg compute it.
    Multiply,
}

struct Ima {
    predictor: i32,
    index: i32,
    expansion: ImaExpansion,
}

impl Ima {
    /// One nibble, as the IMA reference (and Microsoft's imaadpcm) expands it: the step's
    /// shifted parts summed. The game hands IMA ADPCM to Miles' AIL_decompress_ADPCM
    /// whose rounding isn't visible from the engine
    /// decoders that compute ((2n + 1) * step) >> 3 instead (symphonia, ffmpeg) differ from this
    /// by a few units in the last place.
    fn nibble(&mut self, n: u8) -> i16 {
        let step = IMA_STEPS[self.index as usize];
        let mut diff = match self.expansion {
            ImaExpansion::Multiply => ((2 * (n & 7) as i32 + 1) * step) >> 3,
            ImaExpansion::ShiftAdd => {
                let mut diff = step >> 3;
                if n & 4 != 0 {
                    diff += step;
                }
                if n & 2 != 0 {
                    diff += step >> 1;
                }
                if n & 1 != 0 {
                    diff += step >> 2;
                }
                diff
            }
        };
        if n & 8 != 0 {
            diff = -diff;
        }
        self.predictor = (self.predictor + diff).clamp(-32768, 32767);
        self.index = (self.index + IMA_INDEX[n as usize & 15]).clamp(0, 88);
        self.predictor as i16
    }
}

/// IMA ADPCM in WAVE (0x11): blocks of block_align bytes, each with a 4-byte header per channel
/// (first sample, step index) and then 4-byte groups of 8 nibbles per channel in turn, low
/// nibble first.
pub fn ima_adpcm(data: &[u8], f: &Format, expansion: ImaExpansion) -> Result<Pcm> {
    let ch = f.channels as usize;
    let block = f.block_align as usize;
    if block <= 4 * ch {
        return Err(bad("IMA ADPCM block too small"));
    }
    let mut samples = Vec::new();
    for b in data.chunks(block) {
        if b.len() < 4 * ch {
            break;
        }
        let mut states: Vec<Ima> = (0..ch)
            .map(|c| Ima { predictor: i16::from_le_bytes([b[4 * c], b[4 * c + 1]]) as i32, index: (b[4 * c + 2] as i32).clamp(0, 88), expansion })
            .collect();
        let start = samples.len();
        samples.extend(states.iter().map(|s| s.predictor as i16));
        let groups = (b.len() - 4 * ch) / (4 * ch);
        samples.resize(start + ch * (1 + groups * 8), 0);
        for g in 0..groups {
            for (c, state) in states.iter_mut().enumerate() {
                let at = 4 * ch + (g * ch + c) * 4;
                for (i, &byte) in b[at..at + 4].iter().enumerate() {
                    for (h, n) in [byte & 15, byte >> 4].into_iter().enumerate() {
                        let frame = 1 + g * 8 + i * 2 + h;
                        samples[start + frame * ch + c] = state.nibble(n);
                    }
                }
            }
        }
    }
    Ok(Pcm { rate: f.rate, channels: f.channels, samples, bad_frames: 0 })
}

const MS_ADAPT: [i32; 16] = [230, 230, 230, 230, 307, 409, 512, 614, 768, 614, 512, 409, 307, 230, 230, 230];
const MS_COEFS: [(i32, i32); 7] = [(256, 0), (512, -256), (0, 0), (192, 64), (240, 0), (460, -208), (392, -232)];

/// Microsoft ADPCM (0x02): a header per channel (coefficient index, delta, two samples, the
/// older first out), then nibbles high first, channels alternating.
fn ms_adpcm(data: &[u8], f: &Format) -> Result<Pcm> {
    let ch = f.channels as usize;
    let block = f.block_align as usize;
    if ch == 0 || ch > 2 || block < 7 * ch {
        return Err(bad("MS ADPCM: unsupported channels or block size"));
    }
    // The coefficient table from the fmt extension (cbSize, samples per block, count, pairs).
    let mut coefs: Vec<(i32, i32)> = MS_COEFS.to_vec();
    if let (Some(n), true) = (u16_at(&f.extra, 4), f.extra.len() >= 6) {
        let read: Vec<(i32, i32)> = (0..n as usize)
            .filter_map(|i| Some((u16_at(&f.extra, 6 + i * 4)? as i16 as i32, u16_at(&f.extra, 8 + i * 4)? as i16 as i32)))
            .collect();
        if !read.is_empty() {
            coefs = read;
        }
    }
    let mut samples = Vec::new();
    for b in data.chunks(block) {
        if b.len() < 7 * ch {
            break;
        }
        let i16_at = |o: usize| i16::from_le_bytes([b[o], b[o + 1]]) as i32;
        let mut pred = vec![(0, 0); ch];
        let mut delta = vec![0; ch];
        let mut s1 = vec![0; ch];
        let mut s2 = vec![0; ch];
        for c in 0..ch {
            pred[c] = *coefs.get(b[c] as usize).ok_or_else(|| bad("MS ADPCM: bad coefficient index"))?;
            delta[c] = i16_at(ch + 2 * c);
            s1[c] = i16_at(3 * ch + 2 * c);
            s2[c] = i16_at(5 * ch + 2 * c);
        }
        samples.extend(s2.iter().map(|&s| s as i16));
        samples.extend(s1.iter().map(|&s| s as i16));
        let mut c = 0;
        for &byte in &b[7 * ch..] {
            for n in [byte >> 4, byte & 15] {
                let signed = ((n as i32) << 28) >> 28;
                let (c1, c2) = pred[c];
                let predicted = (s1[c] as i64 * c1 as i64 + s2[c] as i64 * c2 as i64) >> 8;
                let sample = (predicted + signed as i64 * delta[c] as i64).clamp(-32768, 32767) as i32;
                s2[c] = s1[c];
                s1[c] = sample;
                delta[c] = (((MS_ADAPT[n as usize] as i64 * delta[c] as i64) >> 8)
                    .clamp(16, (i32::MAX / 768) as i64)) as i32;
                samples.push(sample as i16);
                c = (c + 1) % ch;
            }
        }
    }
    samples.truncate(samples.len() / ch * ch);
    Ok(Pcm { rate: f.rate, channels: f.channels, samples, bad_frames: 0 })
}

/// MPEG audio frames (no tag) through symphonia's layer III decoder. Frames it rejects are
/// skipped and counted.
pub fn mp3(data: &[u8]) -> Result<Pcm> {
    let data = match id3_len(data) {
        Some(len) => &data[len.min(data.len())..],
        None => data,
    };
    let stream = MediaSourceStream::new(Box::new(Cursor::new(data.to_vec())), Default::default());
    let mut reader = MpaReader::try_new(stream, &FormatOptions::default()).map_err(|e| bad(format!("MP3: {e}")))?;
    let params = reader.default_track().ok_or_else(|| bad("MP3: no track"))?.codec_params.clone();
    let mut decoder = MpaDecoder::try_new(&params, &DecoderOptions::default()).map_err(|e| bad(format!("MP3: {e}")))?;
    let mut out = Pcm::default();
    // The sample buffer and the frames it holds.
    let mut buffer: Option<(SampleBuffer<i16>, u64)> = None;
    loop {
        let packet = match reader.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymphoniaError::ResetRequired) => break,
            Err(e) => return Err(bad(format!("MP3: {e}"))),
        };
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => {
                out.bad_frames += 1;
                continue;
            }
            Err(e) => return Err(bad(format!("MP3: {e}"))),
        };
        let spec = *decoded.spec();
        let channels = spec.channels.count() as u16;
        if out.rate == 0 {
            out.rate = spec.rate;
            out.channels = channels;
        } else if out.rate != spec.rate || out.channels != channels {
            // A frame of another format in the middle of a stream: skipped.
            out.bad_frames += 1;
            continue;
        }
        let needed = decoded.capacity() as u64;
        if buffer.as_ref().is_none_or(|(_, frames)| *frames < needed) {
            buffer = Some((SampleBuffer::new(needed, spec), needed));
        }
        let (b, _) = buffer.as_mut().expect("just made");
        b.copy_interleaved_ref(decoded);
        out.samples.extend_from_slice(b.samples());
    }
    if out.rate == 0 {
        return Err(bad("MP3: no frames decoded"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave(tag: u16, channels: u16, rate: u32, bits: u16, block: u16, extra: &[u8], data: &[u8]) -> Vec<u8> {
        let mut fmt = Vec::new();
        fmt.extend(tag.to_le_bytes());
        fmt.extend(channels.to_le_bytes());
        fmt.extend(rate.to_le_bytes());
        fmt.extend((rate * block as u32).to_le_bytes());
        fmt.extend(block.to_le_bytes());
        fmt.extend(bits.to_le_bytes());
        fmt.extend(extra);
        let mut body = b"WAVEfmt ".to_vec();
        body.extend((fmt.len() as u32).to_le_bytes());
        body.extend(&fmt);
        body.extend(b"data");
        body.extend((data.len() as u32).to_le_bytes());
        body.extend(data);
        let mut out = b"RIFF".to_vec();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        out
    }

    #[test]
    fn pcm_16_and_8_bit() {
        let d = wave(1, 2, 22050, 16, 4, &[], &[1, 0, 0xff, 0xff, 0, 0x80, 0xff, 0x7f]);
        let info = probe(&d).unwrap();
        assert_eq!((info.container, info.codec), (Container::Wave, Codec::Pcm));
        let p = decode(&d).unwrap();
        assert_eq!((p.rate, p.channels, p.samples.as_slice()), (22050, 2, &[1, -1, -32768, 32767][..]));
        let d = wave(1, 1, 11025, 8, 1, &[], &[0, 128, 255]);
        assert_eq!(decode(&d).unwrap().samples, [-32768, 0, 127 << 8]);
    }

    #[test]
    fn the_games_length_formula() {
        // 22050 Hz 16-bit mono, 44100 bytes: 1000 ms.
        let d = wave(1, 1, 22050, 16, 2, &[], &vec![0; 44100]);
        assert_eq!(probe(&d).unwrap().game_length_ms(), Some(1000));
        // Stereo: data_len / channels first (integer), 3 bytes over.
        let d = wave(1, 2, 44100, 16, 4, &[], &vec![0; 176403]);
        assert_eq!(probe(&d).unwrap().game_length_ms(), Some(1000));
        // ADPCM: 4 bits a sample.
        let d = wave(0x11, 1, 22050, 4, 512, &[2, 0, 0xf9, 3], &vec![0; 11025]);
        assert_eq!(probe(&d).unwrap().game_length_ms(), Some(1000));
        // Truncated, not rounded: 1000 bytes at 22050 Hz 16-bit are 22.67 ms, so 22 (it was 23).
        assert_eq!(game_length(1000, 1, 22050, 16), 22);
        // The bytes times 1000 first, then times 8.0 / (rate x bits): 441 bytes are exactly 10 ms.
        assert_eq!(game_length(441, 1, 22050, 16), 10);
        assert_eq!(game_length(1001, 2, 11025, 8), 45);
        // A rate and bits product of 0 divides to infinity: the integer indefinite's low half, 0.
        assert_eq!(game_length(1000, 1, 0x8000_0000, 2), 0);
    }

    #[test]
    fn mp3_behind_a_wave_header_is_found() {
        // The 58-byte header StreamMusic and StreamVoice use: RIFF size 50, fmt (18 bytes),
        // fact, data of size 0, then the frames.
        let mut d = b"RIFF\x32\0\0\0WAVEfmt \x12\0\0\0\x01\0\x01\0\x22\x56\0\0\x22\x56\0\0\x01\0\x08\0\0\0fact\x04\0\0\0\0\0\0\0data\0\0\0\0".to_vec();
        assert_eq!(d.len(), 58);
        d.extend([0xff, 0xf3, 0x80, 0x64, 0, 0]);
        let info = probe(&d).unwrap();
        assert_eq!((info.container, info.codec, info.data.start), (Container::WaveMp3, Codec::Mp3, 58));
        assert_eq!(info.game_length_ms(), None);
    }

    #[test]
    fn wave_behind_the_mpeg_prefix_is_found() {
        let mut d = vec![0u8; PREFIX_LEN];
        d[..4].copy_from_slice(&[0xff, 0xf3, 0x60, 0xc4]);
        d.extend(wave(1, 1, 22050, 16, 2, &[], &[5, 0, 6, 0]));
        let info = probe(&d).unwrap();
        assert_eq!((info.container, info.riff_at), (Container::PrefixedWave, Some(PREFIX_LEN)));
        assert_eq!(decode(&d).unwrap().samples, [5, 6]);
    }

    #[test]
    fn ima_adpcm_block() {
        // One mono block: first sample 1000 at step index 10, then 8 nibbles.
        let mut block = vec![0xe8, 0x03, 10, 0];
        block.extend([0x77, 0x00, 0x88, 0xf1]);
        let d = wave(0x11, 1, 22050, 4, block.len() as u16, &[2, 0, 9, 0], &block);
        let p = decode(&d).unwrap();
        assert_eq!(p.samples.len(), 9);
        assert_eq!(p.samples[0], 1000);
        // Nibble 7 at step 19: 19/8 + 19 + 19/2 + 19/4 = 2 + 19 + 9 + 4 = 34.
        assert_eq!(p.samples[1], 1034);
    }

    #[test]
    fn bmu_is_mp3_behind_8_bytes() {
        let info = probe(b"BMU V1.0\xff\xfb\x90\x00").unwrap();
        assert_eq!((info.container, info.codec, info.data.start), (Container::Bmu, Codec::Mp3, 8));
    }

    #[test]
    fn junk_is_an_error() {
        assert!(decode(b"OggS....").is_err());
        assert!(probe(b"RIFF\0\0\0\0AVI ").is_err());
    }

    #[test]
    fn ms_adpcm_survives_repeated_max_adapt_nibbles_and_extreme_coefs() {
        // Custom fmt extra coef pair (-32768, -32768) + initial samples (-32768, -32768) +
        // 32 consecutive 0x88 nibbles (3x step growth per nibble): must not overflow i32.
        let mut extra = Vec::new();
        extra.extend(10u16.to_le_bytes()); // cbSize
        extra.extend(66u16.to_le_bytes()); // samples per block
        extra.extend(1u16.to_le_bytes()); // num coefs = 1
        extra.extend((-32768i16).to_le_bytes());
        extra.extend((-32768i16).to_le_bytes());
        let mut block = vec![0u8]; // pred index 0
        block.extend(32767i16.to_le_bytes()); // delta
        block.extend((-32768i16).to_le_bytes()); // s1
        block.extend((-32768i16).to_le_bytes()); // s2
        block.extend([0x88u8; 32]);
        let d = wave(FORMAT_MS_ADPCM, 1, 22050, 4, block.len() as u16, &extra, &block);
        let pcm = decode(&d).unwrap();
        assert_eq!(pcm.samples.len(), 2 + 64);
    }
}
