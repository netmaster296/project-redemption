//! Bink audio, the DCT kind (every KOTOR II movie's track: flags 0x7000, 16-bit stereo DCT, at
//! 32000, 44100 or 48000 Hz).
//!
//! A frame's audio packet is a 32-bit count of the bytes it decodes to, then blocks, each on a
//! 32-bit boundary. A block is 2 bits, then for each channel: the first two coefficients as
//! floats (5-bit exponent, 23-bit mantissa, sign), a quantiser (8 bits) for each critical band,
//! then the other coefficients in runs (a run length, a width, then each value of that many
//! bits and a sign); an inverse DCT (DCT-III) of the frame length makes the samples. Each block
//! gives frame_len - frame_len/16 samples a channel; its first frame_len/16 are crossfaded with
//! the last block's tail.
//!
//! The frame length is 2048 samples at 44100 Hz and above, 1024 from 22050, else 512. The
//! band edges are the WMA critical frequencies. The RDFT kind (flags without 0x1000) is not
//! implemented: no KOTOR II file uses it.

use std::f64::consts::PI;

use crate::bits::Bits;
use crate::container::{AudioTrack, Error};

/// The WMA critical band edges, Hz.
const CRITICAL_FREQS: [u32; 25] = [100, 200, 300, 400, 510, 630, 770, 920, 1080, 1270, 1480, 1720, 2000, 2320, 2700, 3150, 3700, 4400, 5300, 6400, 7700, 9500, 12000, 15500, 24500];

/// A coefficient run's length in groups of 8, when its first bit is set.
const RLE_LENS: [usize; 16] = [2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 14, 15, 16, 32, 64];

/// The channels one block codes (more are coded in further blocks of the same packet).
const MAX_BLOCK_CHANNELS: usize = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioStats {
    pub packets: u32,
    pub blocks: u32,
    /// Packets that failed partway (the blocks before stay).
    pub errors: u32,
    /// What the packets' headers say they decode to, and what came out (bytes of 16-bit; the
    /// same once each packet is cut to its count).
    pub reported_bytes: u64,
    pub decoded_bytes: u64,
}

pub struct AudioDecoder {
    pub sample_rate: u32,
    pub channels: usize,
    frame_len: usize,
    overlap_len: usize,
    num_bands: usize,
    bands: [usize; 26],
    root: f32,
    quant_table: [f32; 96],
    previous: Vec<Vec<f32>>,
    planar: Vec<Vec<f32>>,
    first: bool,
    dct: Dct3,
    pub stats: AudioStats,
}

impl AudioDecoder {
    pub fn new(track: &AudioTrack) -> Result<AudioDecoder, Error> {
        if !track.dct() {
            return Err(Error::Unsupported("RDFT audio (no KOTOR II movie has it)".into()));
        }
        AudioDecoder::with(track.sample_rate, track.channels() as usize)
    }

    pub fn with(sample_rate: u32, channels: usize) -> Result<AudioDecoder, Error> {
        if sample_rate == 0 || !(1..=6).contains(&channels) {
            return Err(Error::Unsupported(format!("audio of {channels} channels at {sample_rate} Hz")));
        }
        let frame_len_bits = if sample_rate < 22050 {
            9
        } else if sample_rate < 44100 {
            10
        } else {
            11
        };
        let frame_len = 1usize << frame_len_bits;
        let overlap_len = frame_len / 16;
        let half = (sample_rate as u64).div_ceil(2) as u32;
        let root = (frame_len as f64 / ((frame_len as f64).sqrt() * 32768.0)) as f32;
        let quant_table = std::array::from_fn(|i| (i as f32 * 0.152_891_65_f32).exp() * root);
        let mut num_bands = 1;
        while num_bands < 25 {
            if half <= CRITICAL_FREQS[num_bands - 1] {
                break;
            }
            num_bands += 1;
        }
        let mut bands = [0usize; 26];
        bands[0] = 2;
        for i in 1..num_bands {
            bands[i] = ((CRITICAL_FREQS[i - 1] as usize * frame_len) / half as usize) & !1;
        }
        bands[num_bands] = frame_len;
        Ok(AudioDecoder {
            sample_rate,
            channels,
            frame_len,
            overlap_len,
            num_bands,
            bands,
            root,
            quant_table,
            previous: vec![vec![0.0; overlap_len]; channels],
            planar: vec![vec![0.0; frame_len]; channels],
            first: true,
            dct: Dct3::new(frame_len),
            stats: AudioStats::default(),
        })
    }

    /// Samples a channel each block gives.
    pub fn block_samples(&self) -> usize {
        self.frame_len - self.overlap_len
    }

    /// Back to before the first block (the first block isn't crossfaded).
    pub fn reset(&mut self) {
        self.first = true;
        for p in &mut self.previous {
            p.fill(0.0);
        }
    }

    /// Decodes one frame's audio packet, appending interleaved samples (-1..1) to `out`: what
    /// its blocks decode to, cut to the count the packet starts with (only the last packet of
    /// a movie says less than its blocks hold).
    pub fn decode(&mut self, packet: &[u8], out: &mut Vec<f32>) -> Result<(), Error> {
        if packet.is_empty() {
            return Ok(());
        }
        self.stats.packets += 1;
        if packet.len() < 4 {
            self.stats.errors += 1;
            return Err(Error::Corrupt("an audio packet under 4 bytes".into()));
        }
        let reported = u32::from_le_bytes([packet[0], packet[1], packet[2], packet[3]]) as usize;
        self.stats.reported_bytes += reported as u64;
        let start = out.len();
        let result = self.decode_blocks(packet, out);
        // The packet's count is what it plays: the last packet's final block is partial.
        let samples = reported / 2;
        if out.len() - start > samples {
            out.truncate(start + samples);
        }
        self.stats.decoded_bytes += ((out.len() - start) * 2) as u64;
        result
    }

    fn decode_blocks(&mut self, packet: &[u8], out: &mut Vec<f32>) -> Result<(), Error> {
        let mut b = Bits::new(packet);
        b.skip(32);
        let n = self.block_samples();
        // Take reusable planar buffers out of `self` to satisfy the borrow checker with zero allocs.
        let mut planar = std::mem::take(&mut self.planar);
        let res = (|| {
            while b.left() > 0 {
                let mut offset = 0;
                while offset < self.channels {
                    let count = MAX_BLOCK_CHANNELS.min(self.channels - offset);
                    if let Err(e) = self.decode_block(&mut b, &mut planar, offset, count) {
                        self.stats.errors += 1;
                        return Err(e);
                    }
                    offset += MAX_BLOCK_CHANNELS;
                    b.align32();
                }
                self.stats.blocks += 1;
                let start = out.len();
                out.resize(start + n * self.channels, 0.0);
                if self.channels == 2 {
                    let (ch0, ch1) = (&planar[0][..n], &planar[1][..n]);
                    let dst = &mut out[start..start + n * 2];
                    for (pair, (&s0, &s1)) in dst.chunks_exact_mut(2).zip(ch0.iter().zip(ch1.iter())) {
                        pair[0] = s0;
                        pair[1] = s1;
                    }
                } else {
                    for (c, ch) in planar.iter().enumerate() {
                        for i in 0..n {
                            out[start + i * self.channels + c] = ch[i];
                        }
                    }
                }
            }
            Ok(())
        })();
        self.planar = planar;
        res
    }

    fn decode_block(&mut self, b: &mut Bits, out: &mut [Vec<f32>], offset: usize, channels: usize) -> Result<(), Error> {
        b.skip(2);
        let mut quant = [0f32; 25];
        for coeffs in out[offset..offset + channels].iter_mut() {
            if b.left() < 58 {
                return Err(Error::Corrupt("an audio block past the packet".into()));
            }
            coeffs[0] = read_float(b) * self.root;
            coeffs[1] = read_float(b) * self.root;
            if b.left() < self.num_bands as isize * 8 {
                return Err(Error::Corrupt("audio band quantisers past the packet".into()));
            }
            for q in quant.iter_mut().take(self.num_bands) {
                *q = self.quant_table[(b.read(8) as usize).min(95)];
            }
            let mut k = 0;
            let mut q = quant[0];
            let mut i = 2;
            while i < self.frame_len {
                let j = if b.bit() { i + RLE_LENS[b.read(4) as usize] * 8 } else { i + 8 };
                let j = j.min(self.frame_len);
                let width = b.read(4);
                if width == 0 {
                    coeffs[i..j].fill(0.0);
                    i = j;
                    while self.bands[k] < i {
                        q = quant[k];
                        k += 1;
                    }
                } else {
                    while i < j {
                        if self.bands[k] == i {
                            q = quant[k];
                            k += 1;
                        }
                        let coeff = b.read(width);
                        coeffs[i] = if coeff == 0 {
                            0.0
                        } else if b.bit() {
                            -q * coeff as f32
                        } else {
                            q * coeff as f32
                        };
                        i += 1;
                    }
                }
            }
            coeffs[0] /= 0.5;
            self.dct.inverse(coeffs);
        }
        let count = (self.overlap_len * channels) as f32;
        let tail = self.frame_len - self.overlap_len;
        let range = offset..offset + channels;
        for (k, (samples, previous)) in out[range.clone()].iter_mut().zip(&mut self.previous[range]).enumerate() {
            if !self.first {
                // The fade's step runs across the channels interleaved: j = k, k + channels, ...
                let mut j = k;
                for (s, &p) in samples.iter_mut().zip(previous.iter()) {
                    *s = (p * (count - j as f32) + *s * j as f32) / count;
                    j += channels;
                }
            }
            previous.copy_from_slice(&samples[tail..]);
        }
        self.first = false;
        Ok(())
    }
}

/// A float as the audio codes it: 5 bits of exponent, 23 of mantissa, a sign.
fn read_float(b: &mut Bits) -> f32 {
    let power = b.read(5) as i32;
    let mantissa = b.read(23) as f32;
    let f = mantissa * 2f32.powi(power - 23);
    if b.bit() { -f } else { f }
}

/// The inverse DCT the audio uses (a DCT-III): y[i] = 2/N (x[0]/2 + sum over k >= 1 of
/// x[k] cos(pi k (i + 1/2) / N)), computed through one complex FFT of N points: with
/// u[k] = x[k] e^(i pi k / 2N) (x[0] halved) and U its transform (positive exponent),
/// y[2m] = Re U[m] and y[2m+1] = Re U[N-1-m]. (The decoder doubles the first coefficient
/// first, so it counts in full.)
struct Dct3 {
    n: usize,
    /// e^(i pi k / 2N) * 2/N.
    pre: Vec<(f64, f64)>,
    /// e^(2 pi i k / N) for k < N/2.
    twiddle: Vec<(f64, f64)>,
    bitrev: Vec<usize>,
    work: Vec<(f64, f64)>,
}

impl Dct3 {
    fn new(n: usize) -> Dct3 {
        let scale = 2.0 / n as f64;
        let pre = (0..n).map(|k| {
            let a = PI * k as f64 / (2.0 * n as f64);
            (a.cos() * scale, a.sin() * scale)
        });
        let twiddle = (0..n / 2).map(|k| {
            let a = 2.0 * PI * k as f64 / n as f64;
            (a.cos(), a.sin())
        });
        let bits = n.trailing_zeros();
        let bitrev = (0..n).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect();
        Dct3 { n, pre: pre.collect(), twiddle: twiddle.collect(), bitrev, work: vec![(0.0, 0.0); n] }
    }

    fn inverse(&mut self, data: &mut [f32]) {
        let n = self.n;
        for k in 0..n {
            let (c, s) = self.pre[k];
            let x = if k == 0 { data[0] as f64 * 0.5 } else { data[k] as f64 };
            self.work[self.bitrev[k]] = (x * c, x * s);
        }
        let w = &mut self.work;
        let mut size = 2;
        while size <= n {
            let half = size / 2;
            let step = n / size;
            for start in (0..n).step_by(size) {
                for j in 0..half {
                    let (tc, ts) = self.twiddle[j * step];
                    let (ar, ai) = w[start + j];
                    let (br, bi) = w[start + j + half];
                    let (pr, pi) = (br * tc - bi * ts, br * ts + bi * tc);
                    w[start + j] = (ar + pr, ai + pi);
                    w[start + j + half] = (ar - pr, ai - pi);
                }
            }
            size *= 2;
        }
        for m in 0..n / 2 {
            data[2 * m] = w[m].0 as f32;
            data[2 * m + 1] = w[n - 1 - m].0 as f32;
        }
    }
}

/// -1..1 to 16-bit, rounded and clamped, writing into a caller-provided buffer.
pub fn to_i16_into(samples: &[f32], out: &mut Vec<i16>) {
    out.clear();
    out.reserve(samples.len());
    out.extend(samples.iter().map(|&s| (s * 32768.0).round().clamp(-32768.0, 32767.0) as i16));
}

/// -1..1 to 16-bit, rounded and clamped.
pub fn to_i16(samples: &[f32]) -> Vec<i16> {
    let mut out = Vec::with_capacity(samples.len());
    to_i16_into(samples, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn direct(x: &[f32]) -> Vec<f64> {
        let n = x.len();
        (0..n).map(|i| (0..n).map(|k| x[k] as f64 * if k == 0 { 0.5 } else { 1.0 } * (PI * k as f64 * (i as f64 + 0.5) / n as f64).cos()).sum::<f64>() * 2.0 / n as f64).collect()
    }

    #[test]
    fn the_fast_dct_matches_the_sum() {
        for n in [16, 512, 2048] {
            let x: Vec<f32> = (0..n).map(|k| ((k * 7919 % 113) as f32 - 56.0) / 50.0).collect();
            let want = direct(&x);
            let mut got = x.clone();
            Dct3::new(n).inverse(&mut got);
            for i in 0..n {
                assert!((got[i] as f64 - want[i]).abs() < 1e-4, "n {n} i {i}: {} vs {}", got[i], want[i]);
            }
        }
    }

    #[test]
    fn frame_lengths_and_bands_follow_the_rate() {
        let d = AudioDecoder::with(48000, 2).unwrap();
        assert_eq!((d.frame_len, d.overlap_len, d.block_samples()), (2048, 128, 1920));
        // 24000 Hz is under the 25th edge only: all 25 bands.
        assert_eq!(d.num_bands, 25);
        assert_eq!(&d.bands[..4], &[2, 8, 16, 24]);
        assert_eq!(d.bands[25], 2048);
        let d = AudioDecoder::with(32000, 2).unwrap();
        assert_eq!((d.frame_len, d.num_bands), (1024, 25));
        let d = AudioDecoder::with(22050, 1).unwrap();
        assert_eq!(d.num_bands, 23);
        assert_eq!(d.frame_len, 1024);
        assert_eq!(AudioDecoder::with(11025, 1).unwrap().frame_len, 512);
    }

    #[test]
    fn reads_the_coded_floats() {
        // power 23, mantissa 5, sign 0: 5.0; power 20, mantissa 3, sign 1: -0.375.
        let word: u64 = 23 | 5 << 5 | 20 << 29 | 3 << 34 | 1 << 57;
        let bytes = word.to_le_bytes();
        let mut b = Bits::new(&bytes);
        assert_eq!(read_float(&mut b), 5.0);
        assert_eq!(read_float(&mut b), -0.375);
    }
}
