//! CExoSoundSourceInternal's setters and rate helpers at, as the game
//! computes them. system.rs's `SoundSystem` runs them on its sources
//! the Miles calls around them (Pause, AIL_set_sample_playback_rate, Resume) are the backend's.
//!
//! - SetFixedVariance: [`fixed_variance_accepted`] or 0; stored, the pitch
//! variance cleared, the same pause, [`fixed_variance_frequency`] into, resume; 1.
//! - CalculatePitchVarianceFrequency and CalculateFixedVarianceFrequency:
//! the rates, truncated (`fistp` under a control word with `or 0xc00`).
//! - SetOneShotDelay, with the system up: = the delay, = the
//! low-resolution time, AddToDelayedOneShotList.
//! - : levels.rs `ambient_scaled` (group 4, or 21 with a 2D sample).

/// The x87 load of a float argument and its store : a signalling NaN
/// comes back quiet.
fn quiet(v: f32) -> f32 {
    if v.is_nan() { f32::from_bits(v.to_bits() | 0x0040_0000) } else { v }
}

/// SetPitchVariance's clamp: `fcomp 0.0; test ah, 5; jp` keeps the value
/// unless it is below 0 (a NaN and both zeros pass), then `fcomp 1.0; test ah, 0x41; jne` makes
/// it 1.0 only when it is above 1 (a NaN stays). Returns what is stored.
pub fn clamp_pitch_variance(v: f32) -> f32 {
    let v = quiet(v);
    let low = if v < 0.0 { 0.0 } else { v };
    if low > 1.0 { 1.0 } else { low }
}

/// SetFixedVariance's test: `fcomp 2.0; test ah, 0x41; jp` refuses above 2
/// and a NaN, `fcomp 0.5; test ah, 1; jne` below 0.5. 0.5 and 2.0 themselves are taken.
pub fn fixed_variance_accepted(v: f32) -> bool {
    (0.5..=2.0).contains(&v)
}

/// `fild qword (rate, 0)`, the products, `fistp qword` truncating: the low dword.
fn trunc_low(x: f64) -> u32 {
    x.trunc() as i64 as u32
}

pub fn pitch_variance_frequency(rate: u32, variance: f32, pitch_rate: u32, mut rand: impl FnMut() -> i32) -> u32 {
    let r = rand() as u32 & 0x8000_0001;
    let parity = if (r as i32) < 0 { (r.wrapping_sub(1) | 0xffff_fffe).wrapping_add(1) } else { r };
    let variance = quiet(variance) as f64;
    if parity != 0 {
        let range = trunc_low(rate as f64 * variance);
        if range != 0 {
            return (rand() as u32 % range).wrapping_add(pitch_rate);
        }
    } else {
        let range = trunc_low(rate as f64 * 0.5 * variance);
        if range != 0 {
            return pitch_rate.wrapping_sub(rand() as u32 % range);
        }
    }
    pitch_rate
}

pub fn fixed_variance_frequency(rate: u32, variance: f32) -> u32 {
    trunc_low(rate as f64 * quiet(variance) as f64)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::rand::CrtRand;

    #[test]
    fn the_pitch_variance_is_clamped_as_the_flags_test_it() {
        assert_eq!(clamp_pitch_variance(0.25), 0.25);
        assert_eq!(clamp_pitch_variance(-0.5), 0.0);
        assert_eq!(clamp_pitch_variance(1.5), 1.0);
        assert_eq!(clamp_pitch_variance(1.0), 1.0);
        assert_eq!(clamp_pitch_variance(-0.0).to_bits(), 0x8000_0000, "-0 is not below 0");
        assert_eq!(clamp_pitch_variance(f32::INFINITY), 1.0);
        assert_eq!(clamp_pitch_variance(f32::NEG_INFINITY), 0.0);
        // A NaN passes both tests; a signalling one comes back quiet from the x87.
        assert_eq!(clamp_pitch_variance(f32::from_bits(0x7f80_0001)).to_bits(), 0x7fc0_0001);
        assert!(clamp_pitch_variance(f32::NAN).is_nan());
    }

    #[test]
    fn the_fixed_variance_is_refused_outside_a_half_to_two() {
        for (v, ok) in [(0.5f32, true), (2.0, true), (1.0, true), (0.499_999_97, false), (2.000_000_2, false), (0.0, false), (-1.0, false), (f32::NAN, false), (f32::INFINITY, false)] {
            assert_eq!(fixed_variance_accepted(v), ok, "{v}");
        }
    }

    /// The rates truncate (the control word's `or 0xc00`): 22050 × 0.15 = 3307.5 is 3307.
    #[test]
    fn the_rates_truncate() {
        assert_eq!(fixed_variance_frequency(22050, 1.5), 33075);
        assert_eq!(fixed_variance_frequency(22050, 0.15f32), (22050.0 * 0.15f32 as f64) as u32);
        assert_eq!(fixed_variance_frequency(44100, 0.7), 30869, "30869.99... truncated");
        // The odd branch: the range is trunc(rate × v); the even: trunc(rate × 0.5 × v).
        let (range_up, range_down) = (3307, 1653);
        let mut draws = vec![1, 1000].into_iter();
        assert_eq!(pitch_variance_frequency(22050, 0.15, 22050, || draws.next().unwrap()), 22050 + 1000 % range_up);
        let mut draws = vec![2, 1000].into_iter();
        assert_eq!(pitch_variance_frequency(22050, 0.15, 22050, || draws.next().unwrap()), 22050 - 1000 % range_down);
        // A range of 0 draws once.
        let mut n = 0;
        assert_eq!(pitch_variance_frequency(22050, 0.0, 22050, || { n += 1; 3 }), 22050);
        assert_eq!(n, 1);
        // The rate it changes is the one it is given (the pitch-varied rate, not the file's).
        let mut draws = vec![1, 5].into_iter();
        assert_eq!(pitch_variance_frequency(22050, 0.5, 20000, || draws.next().unwrap()), 20005);
    }

    /// Against MSVC's rand: the draws and the stream after them.
    #[test]
    fn the_rand_calls_follow_the_branch() {
        for seed in 0..64u32 {
            let mut r = CrtRand::seed(seed);
            let mut count = 0;
            let out = pitch_variance_frequency(22050, 0.2, 22050, || {
                count += 1;
                r.rand()
            });
            let mut check = CrtRand::seed(seed);
            let first = check.rand();
            let want = if first % 2 == 1 { 22050 + check.rand() as u32 % 4410 } else { 22050 - check.rand() as u32 % 2205 };
            assert_eq!((out, count), (want, 2), "seed {seed}");
        }
    }


}
