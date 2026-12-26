//! LIP lip-sync files (resource type 3004): the mouth shape at each moment of a voice-over.
//!
//! | offset | | |
//! | 0 | "LIP V1.0" | the only check LoadLip makes |
//! | 8 | f32 | the length (seconds) of the voice-over |
//! | 12 | u32 | the number of keys |
//! | 16 + 5 i | f32, u8 | key i: its time (seconds), its shape (0-15) |
//!
//! The game keeps the pointer into the resource and reads each key with a memcpy guarded
//! only by `index < count`; it never checks the resource's size. `parse` does (a file shorter
//! than its count says is an error), the install's 39,000-odd files all pass.
//!
//! CSWCCreature::LipSync turns the keys into the head's viseme curve: time i is
//! `(t_i + Lip Delay) / length` (Lip Delay: swkotor2.ini [Sound Options], 0 when absent) and
//! value i is `(shape_i + 1) / 16`; the curve is only used when the first time is exactly 0
//! and the last lies strictly between 0.99999 and 1.00001, and its last time is then set to 1.
//! `Lip::curve` is that arithmetic.

use crate::bytes::Reader;
use crate::{Result, bad};

/// The 16 shapes' names as the community format notes give them (the engine only uses the number:
/// it picks a pose of the head's "talk" animation by it).
pub const SHAPE_NAMES: [&str; 16] = ["neutral", "ee", "eh", "ah", "oh", "ooh", "y", "s", "fv", "nng", "th", "mpb", "td", "sh", "l", "kg"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    /// Seconds into the voice-over.
    pub time: f32,
    /// 0-15.
    pub shape: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lip {
    /// Seconds.
    pub length: f32,
    pub keys: Vec<Key>,
}

/// The curve LipSync hands the head: times as fractions of the voice-over (0 to 1) and the
/// pose each key stands for as a fraction of the "talk" animation.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub times: Vec<f32>,
    pub values: Vec<f32>,
    /// The voice-over's length (the 4th argument of the head's viseme call).
    pub length: f32,
}

impl Lip {
    pub fn parse(data: &[u8]) -> Result<Lip> {
        if !data.starts_with(b"LIP V1.0") {
            return Err(bad("LIP: not a \"LIP V1.0\" file"));
        }
        let mut r = Reader::at(data, 8);
        let length = r.f32()?;
        let count = r.u32()? as usize;
        if count > (data.len() - 16) / 5 {
            return Err(bad(format!("LIP: {count} keys but {} bytes of them", data.len() - 16)));
        }
        let mut keys = Vec::with_capacity(count);
        for _ in 0..count {
            keys.push(Key { time: r.f32()?, shape: r.u8()? });
        }
        Ok(Lip { length, keys })
    }

    /// The bytes `parse` reads back.
    pub fn write(&self) -> Vec<u8> {
        let mut out = b"LIP V1.0".to_vec();
        out.extend(self.length.to_le_bytes());
        out.extend((self.keys.len() as u32).to_le_bytes());
        for k in &self.keys {
            out.extend(k.time.to_le_bytes());
            out.push(k.shape);
        }
        out
    }

    /// CSWCCreature::LipSync's curve with `delay` (swkotor2.ini "Lip Delay"), or None when the
    /// game would not use the file (no keys, or the times not running from 0 to the length).
    /// The x87 divides at 53 bits and stores floats: f64 arithmetic rounded to f32 at each
    /// store, as here.
    pub fn curve(&self, delay: f32) -> Option<Curve> {
        let n = self.keys.len();
        if n == 0 || !self.length.is_finite() || self.length <= 0.0 {
            return None;
        }
        let length = self.length as f64;
        let mut times: Vec<f32> = self.keys.iter().map(|k| (k.time as f64 / length) as f32).collect();
        let values: Vec<f32> = self.keys.iter().map(|k| ((k.shape.min(15) as f64 + 1.0) / 16.0) as f32).collect();
        let last = times[n - 1];
        if !(times[0] == 0.0 && (last as f64) < 1.00001 && (last as f64) > 0.99999) {
            return None;
        }
        let delay = if delay.is_finite() { delay as f64 } else { 0.0 };
        let mut prev = 0.0f32;
        for (t, k) in times.iter_mut().zip(&self.keys) {
            let shifted = (((k.time as f64 + delay) / length) as f32).clamp(0.0, 1.0);
            *t = shifted.max(prev);
            prev = *t;
        }
        times[n - 1] = 1.0;
        Some(Curve { times, values, length: self.length })
    }
}

impl Curve {
    /// The pose (a fraction of the talk animation) `t` seconds into the voice-over: linear
    /// between the keys (an assumption: the Aurora animation player that consumes the curve,
    /// animation type 0x209, is not mapped), held at the ends.
    pub fn value_at(&self, t: f32) -> f32 {
        let (a, b, f) = self.blend_at(t);
        a + (b - a) * f
    }

    /// Direct two-pose blend between the surrounding viseme keyframes `(v_prev, v_next, factor)`
    /// at time `t` seconds (matching Aurora `Gob::Update` /, which evaluates `"talk"`
    /// at the two keyframe shapes and blends directly between those two poses instead of scrubbing
    /// linearly across every unrelated mouth shape between `v_prev` and `v_next`).
    pub fn blend_at(&self, t: f32) -> (f32, f32, f32) {
        if self.times.is_empty() || self.length <= 0.0 {
            return (0.0, 0.0, 0.0);
        }
        let x = (t / self.length).clamp(0.0, 1.0);
        let i = self.times.partition_point(|&k| k <= x);
        if i == 0 {
            let v = self.values[0];
            return (v, v, 0.0);
        }
        if i >= self.times.len() {
            let v = *self.values.last().unwrap_or(&0.0);
            return (v, v, 0.0);
        }
        let (a, b) = (self.times[i - 1], self.times[i]);
        if b <= a {
            let v = self.values[i];
            return (v, v, 0.0);
        }
        let f = ((x - a) / (b - a)).clamp(0.0, 1.0);
        (self.values[i - 1], self.values[i], f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Lip {
        Lip { length: 2.0, keys: vec![Key { time: 0.0, shape: 0 }, Key { time: 1.0, shape: 15 }, Key { time: 2.0, shape: 3 }] }
    }

    #[test]
    fn blend_at_keeps_endpoint_shapes_without_scrubbing_intermediates() {
        let curve = sample().curve(0.0).unwrap();
        let (a, b, f) = curve.blend_at(0.5);
        assert!((a - 1.0 / 16.0).abs() < 1e-6);
        assert!((b - 1.0).abs() < 1e-6);
        assert!((f - 0.5).abs() < 1e-6);
    }

    #[test]
    fn reads_what_it_writes_and_checks_the_layout() {
        let lip = sample();
        let bytes = lip.write();
        assert_eq!(bytes.len(), 16 + 3 * 5);
        assert_eq!(&bytes[..8], b"LIP V1.0");
        assert_eq!(u32::from_le_bytes(bytes[12..16].try_into().unwrap()), 3);
        assert_eq!(f32::from_le_bytes(bytes[21..25].try_into().unwrap()), 1.0);
        assert_eq!(bytes[25], 15);
        assert_eq!(Lip::parse(&bytes).unwrap(), lip);
        assert!(Lip::parse(&bytes[..bytes.len() - 1]).is_err(), "a key short");
        assert!(Lip::parse(b"LIP V2.0xxxxxxxxxxxxxxxx").is_err());
    }

    #[test]
    fn the_curve_is_lipsyncs() {
        let c = sample().curve(0.0).unwrap();
        assert_eq!(c.times, vec![0.0, 0.5, 1.0]);
        assert_eq!(c.values, vec![1.0 / 16.0, 1.0, 4.0 / 16.0]);
        // Lip Delay shifts every time but the last, which is set to 1.
        let d = sample().curve(0.5).unwrap();
        assert_eq!(d.times, vec![0.25, 0.75, 1.0]);
        // A file whose times stop short of the length, or start late, is not used.
        let mut short = sample();
        short.keys[2].time = 1.5;
        assert!(short.curve(0.0).is_none());
        let mut late = sample();
        late.keys[0].time = 0.1;
        assert!(late.curve(0.0).is_none());
        assert!(Lip { length: 1.0, keys: vec![] }.curve(0.0).is_none());
    }

    #[test]
    fn the_pose_follows_the_keys() {
        let c = sample().curve(0.0).unwrap();
        assert_eq!(c.value_at(0.0), 1.0 / 16.0);
        assert!((c.value_at(0.5) - (1.0 / 16.0 + 15.0 / 16.0 * 0.5)).abs() < 1e-6);
        assert_eq!(c.value_at(1.0), 1.0);
        assert_eq!(c.value_at(2.0), 4.0 / 16.0);
        assert_eq!(c.value_at(9.0), 4.0 / 16.0);
    }

    #[test]
    fn curve_preserves_monotonicity_and_clamps_shapes() {
        let mut lip = sample();
        lip.keys[1].shape = 250; // out-of-range shape must clamp to 15 (value <= 1.0)
        let pos = lip.curve(1.5).unwrap();
        assert!(pos.times.windows(2).all(|w| w[0] <= w[1]), "{:?}", pos.times);
        assert!(pos.times.iter().all(|&t| (0.0..=1.0).contains(&t)), "{:?}", pos.times);
        assert!(pos.values.iter().all(|&v| (0.0..=1.0).contains(&v)), "{:?}", pos.values);
        let neg = lip.curve(-1.5).unwrap();
        assert!(neg.times.windows(2).all(|w| w[0] <= w[1]), "{:?}", neg.times);
        assert!(neg.times.iter().all(|&t| (0.0..=1.0).contains(&t)), "{:?}", neg.times);
    }
}
