//! ITU-R BT.601 studio-range YCbCr (4:2:0) to RGBA conversion for decoded video frames.
//!
//! Each chroma sample covers its 2x2 luma block:
//! - Y' = 1.164383 * max(Y - 16, 0)
//! - R = clamp(Y' + 1.596027 * (V - 128), 0, 255)
//! - G = clamp(Y' - 0.391762 * (U - 128) - 0.812968 * (V - 128), 0, 255)
//! - B = clamp(Y' + 2.017232 * (U - 128), 0, 255)

use std::sync::OnceLock;

use crate::video::Frame;

struct Tables {
    y: [i32; 256],
    v_r: [i32; 256],
    u_g: [i32; 256],
    v_g: [i32; 256],
    u_b: [i32; 256],
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        // Fixed-point ITU-R BT.601 studio-range coefficients (scale 16384).
        const SCALE: f64 = 16384.0;
        const KY: f64 = 255.0 / 219.0;
        const KR_V: f64 = 255.0 / 224.0 * 1.402;
        const KG_U: f64 = 255.0 / 224.0 * 0.344136;
        const KG_V: f64 = 255.0 / 224.0 * 0.714136;
        const KB_U: f64 = 255.0 / 224.0 * 1.772;
        Tables {
            y: std::array::from_fn(|i| (((i as i32 - 16).max(0) as f64) * KY * SCALE).round() as i32),
            v_r: std::array::from_fn(|i| (((i as i32 - 128) as f64) * KR_V * SCALE).round() as i32),
            u_g: std::array::from_fn(|i| (((128 - i as i32) as f64) * KG_U * SCALE).round() as i32),
            v_g: std::array::from_fn(|i| (((128 - i as i32) as f64) * KG_V * SCALE).round() as i32),
            u_b: std::array::from_fn(|i| (((i as i32 - 128) as f64) * KB_U * SCALE).round() as i32),
        }
    })
}

#[inline]
fn to_u8(fixed: i32) -> u8 {
    ((fixed + 8192) >> 14).clamp(0, 255) as u8
}

/// Converts a single studio-range BT.601 YUV pixel to `(R, G, B)`.
pub fn rgb(y: u8, u: u8, v: u8) -> (u8, u8, u8) {
    let t = tables();
    let yy = t.y[y as usize];
    (
        to_u8(yy + t.v_r[v as usize]),
        to_u8(yy + t.u_g[u as usize] + t.v_g[v as usize]),
        to_u8(yy + t.u_b[u as usize]),
    )
}

/// Writes the frame as top-down RGBA rows (`width * 4` bytes per row), using the
/// alpha plane when present or 255 otherwise.
pub fn to_rgba(frame: &Frame, out: &mut Vec<u8>) {
    let (yp, up, vp) = (frame.y(), frame.u(), frame.v());
    let (w, h) = (yp.width, yp.height);
    out.resize(w * h * 4, 0);
    let t = tables();
    for y in 0..h {
        let yr = &yp.data[y * yp.stride..y * yp.stride + w];
        let ur = &up.data[(y / 2) * up.stride..];
        let vr = &vp.data[(y / 2) * vp.stride..];
        let row = &mut out[y * w * 4..(y + 1) * w * 4];
        for x in 0..w {
            let (u, v) = (ur[x / 2] as usize, vr[x / 2] as usize);
            let yy = t.y[yr[x] as usize];
            let px = &mut row[x * 4..x * 4 + 4];
            px[0] = to_u8(yy + t.v_r[v]);
            px[1] = to_u8(yy + t.u_g[u] + t.v_g[v]);
            px[2] = to_u8(yy + t.u_b[u]);
            px[3] = 255;
        }
        if let Some(ap) = frame.alpha() {
            let ar = &ap.data[y * ap.stride..y * ap.stride + w];
            for x in 0..w {
                row[x * 4 + 3] = ar[x];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_ramp_and_primaries() {
        assert_eq!(rgb(16, 128, 128), (0, 0, 0));
        assert_eq!(rgb(235, 128, 128), (255, 255, 255));
        let (r, g, b) = rgb(81, 90, 240);
        assert!(r > 240 && g < 15 && b < 15);
    }
}
