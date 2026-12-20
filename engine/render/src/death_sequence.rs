pub const RATE_LESS: f32 = 0.2;

/// The client internal's death sequence fields and what
/// UpdateDeathSequence does with them each frame of the main loop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeathSequence {
    /// : running.
    pub active: bool,
    /// : the next update computes the camera's rate.
    pub first: bool,
    /// : the last frame's time, ms (the high resolution timer over 1000, 32 bits).
    pub last_ms: u32,
    /// : seconds since the sequence began.
    pub elapsed: f32,
    /// : the rate -ln(elapsed / 4) / 0.8 from the first update.
    pub rate: f32,
}

impl Default for DeathSequence {
    fn default() -> Self {
        DeathSequence { active: false, first: false, last_ms: 0, elapsed: 0.0, rate: 0.0 }
    }
}

impl DeathSequence {
    pub fn set(&mut self, on: bool) {
        self.active = on;
        self.first = true;
    }

    pub fn update(&mut self, now_ms: u32) {
        let before = self.last_ms;
        self.last_ms = now_ms;
        if !self.active {
            return;
        }
        let diff = now_ms.wrapping_sub(before);
        self.elapsed = (f64::from(diff) / 1000.0 + f64::from(self.elapsed)) as f32;
        if self.first {
            self.first = false;
            // is the natural logarithm (fldln2, fyl2x; the SSE2 path jumps to the CRT's log).
            let quarter = (f64::from(self.elapsed) / 4.0) as f32;
            let ln = f64::from(quarter).ln() as f32;
            self.rate = (-f64::from(ln) / (1.0 - f64::from(RATE_LESS))) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rate_divides_by_one_less_the_f32_fifth() {
        let mut s = DeathSequence::default();
        s.set(true);
        s.update(500);
        assert_eq!(s.elapsed, 0.5);
        let want = (-f64::from((0.125f64).ln() as f32) / (1.0 - f64::from(0.2f32))) as f32;
        assert_eq!(s.rate.to_bits(), want.to_bits());
        assert_eq!(s.rate.to_bits(), 0x4026_5af7);
        assert_ne!(s.rate.to_bits(), ((-f64::from((0.125f64).ln() as f32) / 0.8) as f32).to_bits());
    }
}
