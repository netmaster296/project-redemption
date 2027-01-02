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
    /// Pre-biased by +8192 so rounding shifts are a single `>> 14` with no extra add.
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
            y: std::array::from_fn(|i| (((i as i32 - 16).max(0) as f64) * KY * SCALE).round() as i32 + 8192),
            v_r: std::array::from_fn(|i| (((i as i32 - 128) as f64) * KR_V * SCALE).round() as i32),
            u_g: std::array::from_fn(|i| (((128 - i as i32) as f64) * KG_U * SCALE).round() as i32),
            v_g: std::array::from_fn(|i| (((128 - i as i32) as f64) * KG_V * SCALE).round() as i32),
            u_b: std::array::from_fn(|i| (((i as i32 - 128) as f64) * KB_U * SCALE).round() as i32),
        }
    })
}

#[inline(always)]
fn to_u8(fixed: i32) -> u8 {
    (fixed >> 14).clamp(0, 255) as u8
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

#[inline(always)]
fn write_pair(dst: &mut [u8], y0: u8, y1: u8, cr: i32, cg: i32, cb: i32, y_tbl: &[i32; 256]) {
    let yy0 = y_tbl[y0 as usize];
    dst[0] = to_u8(yy0 + cr);
    dst[1] = to_u8(yy0 + cg);
    dst[2] = to_u8(yy0 + cb);
    dst[3] = 255;
    let yy1 = y_tbl[y1 as usize];
    dst[4] = to_u8(yy1 + cr);
    dst[5] = to_u8(yy1 + cg);
    dst[6] = to_u8(yy1 + cb);
    dst[7] = 255;
}

/// Writes the frame as top-down RGBA rows (`width * 4` bytes per row), using the
/// alpha plane when present or 255 otherwise.
pub fn to_rgba(frame: &Frame, out: &mut Vec<u8>) {
    let (yp, up, vp) = (frame.y(), frame.u(), frame.v());
    let (w, h) = (yp.width, yp.height);
    let total = w * h * 4;
    if out.len() != total {
        out.resize(total, 0);
    }
    let t = tables();
    let y_tbl = &t.y;
    let v_r = &t.v_r;
    let u_g = &t.u_g;
    let v_g = &t.v_g;
    let u_b = &t.u_b;
    let pairs = w / 2;
    let has_odd_x = (w & 1) != 0;
    let row_bytes = w * 4;

    // Process 2x2 luma quads per chroma sample so chroma terms are computed once per 4 pixels.
    let even_h = h & !1;
    for y in (0..even_h).step_by(2) {
        let cy = y >> 1;
        let yr0 = &yp.data[y * yp.stride..y * yp.stride + w];
        let yr1 = &yp.data[(y + 1) * yp.stride..(y + 1) * yp.stride + w];
        let ur = &up.data[cy * up.stride..cy * up.stride + up.width];
        let vr = &vp.data[cy * vp.stride..cy * vp.stride + vp.width];
        let (row0, row1) = out[y * row_bytes..(y + 2) * row_bytes].split_at_mut(row_bytes);

        let r0_pairs = row0[..pairs * 8].chunks_exact_mut(8);
        let r1_pairs = row1[..pairs * 8].chunks_exact_mut(8);
        let y0_pairs = yr0[..pairs * 2].chunks_exact(2);
        let y1_pairs = yr1[..pairs * 2].chunks_exact(2);

        for (((((d0, d1), y0p), y1p), &u), &v) in r0_pairs
            .zip(r1_pairs)
            .zip(y0_pairs)
            .zip(y1_pairs)
            .zip(&ur[..pairs])
            .zip(&vr[..pairs])
        {
            let (u, v) = (u as usize, v as usize);
            let cr = v_r[v];
            let cg = u_g[u] + v_g[v];
            let cb = u_b[u];
            write_pair(d0, y0p[0], y0p[1], cr, cg, cb, y_tbl);
            write_pair(d1, y1p[0], y1p[1], cr, cg, cb, y_tbl);
        }

        if has_odd_x {
            let x = w - 1;
            let u = ur[x >> 1] as usize;
            let v = vr[x >> 1] as usize;
            let cr = v_r[v];
            let cg = u_g[u] + v_g[v];
            let cb = u_b[u];
            let yy0 = y_tbl[yr0[x] as usize];
            let p0 = &mut row0[x * 4..x * 4 + 4];
            p0[0] = to_u8(yy0 + cr);
            p0[1] = to_u8(yy0 + cg);
            p0[2] = to_u8(yy0 + cb);
            p0[3] = 255;
            let yy1 = y_tbl[yr1[x] as usize];
            let p1 = &mut row1[x * 4..x * 4 + 4];
            p1[0] = to_u8(yy1 + cr);
            p1[1] = to_u8(yy1 + cg);
            p1[2] = to_u8(yy1 + cb);
            p1[3] = 255;
        }
    }

    if (h & 1) != 0 {
        let y = h - 1;
        let cy = y >> 1;
        let yr = &yp.data[y * yp.stride..y * yp.stride + w];
        let ur = &up.data[cy * up.stride..cy * up.stride + up.width];
        let vr = &vp.data[cy * vp.stride..cy * vp.stride + vp.width];
        let row = &mut out[y * row_bytes..(y + 1) * row_bytes];
        for (((d, yp2), &u), &v) in row[..pairs * 8]
            .chunks_exact_mut(8)
            .zip(yr[..pairs * 2].chunks_exact(2))
            .zip(&ur[..pairs])
            .zip(&vr[..pairs])
        {
            let (u, v) = (u as usize, v as usize);
            write_pair(d, yp2[0], yp2[1], v_r[v], u_g[u] + v_g[v], u_b[u], y_tbl);
        }
        if has_odd_x {
            let x = w - 1;
            let u = ur[x >> 1] as usize;
            let v = vr[x >> 1] as usize;
            let yy = y_tbl[yr[x] as usize];
            let px = &mut row[x * 4..x * 4 + 4];
            px[0] = to_u8(yy + v_r[v]);
            px[1] = to_u8(yy + u_g[u] + v_g[v]);
            px[2] = to_u8(yy + u_b[u]);
            px[3] = 255;
        }
    }

    if let Some(ap) = frame.alpha() {
        for y in 0..h {
            let ar = &ap.data[y * ap.stride..y * ap.stride + w];
            let row = &mut out[y * row_bytes..(y + 1) * row_bytes];
            for (px, &a) in row.chunks_exact_mut(4).zip(ar.iter()) {
                px[3] = a;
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

    #[test]
    fn unrolled_to_rgba_is_bit_exact_on_even_odd_and_alpha_frames() {
        use crate::video::Plane;
        for &(w, h, alpha) in &[(16usize, 8usize, false), (17, 9, false), (7, 5, true), (1, 1, true)] {
            let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
            let y_stride = w.next_multiple_of(16);
            let c_stride = cw.next_multiple_of(16);
            let mut y_data = vec![0u8; y_stride * h.next_multiple_of(16)];
            let mut u_data = vec![0u8; c_stride * ch.next_multiple_of(16)];
            let mut v_data = vec![0u8; c_stride * ch.next_multiple_of(16)];
            let mut a_data = vec![0u8; y_stride * h.next_multiple_of(16)];
            for yy in 0..h {
                for xx in 0..w {
                    y_data[yy * y_stride + xx] = ((xx * 17 + yy * 31) & 0xff) as u8;
                    a_data[yy * y_stride + xx] = ((xx * 13 + yy * 7 + 5) & 0xff) as u8;
                }
            }
            for cy in 0..ch {
                for cx in 0..cw {
                    u_data[cy * c_stride + cx] = ((cx * 29 + cy * 19 + 40) & 0xff) as u8;
                    v_data[cy * c_stride + cx] = ((cx * 37 + cy * 23 + 90) & 0xff) as u8;
                }
            }
            let mut planes = vec![
                Plane { width: w, height: h, stride: y_stride, rows: h.next_multiple_of(16), data: y_data },
                Plane { width: cw, height: ch, stride: c_stride, rows: ch.next_multiple_of(16), data: u_data },
                Plane { width: cw, height: ch, stride: c_stride, rows: ch.next_multiple_of(16), data: v_data },
            ];
            if alpha {
                planes.push(Plane { width: w, height: h, stride: y_stride, rows: h.next_multiple_of(16), data: a_data });
            }
            let frame = Frame { planes };
            let mut got = Vec::new();
            to_rgba(&frame, &mut got);
            assert_eq!(got.len(), w * h * 4);
            for yy in 0..h {
                for xx in 0..w {
                    let yv = frame.y().data[yy * y_stride + xx];
                    let uv = frame.u().data[(yy / 2) * c_stride + (xx / 2)];
                    let vv = frame.v().data[(yy / 2) * c_stride + (xx / 2)];
                    let (er, eg, eb) = rgb(yv, uv, vv);
                    let ea = frame.alpha().map_or(255, |ap| ap.data[yy * y_stride + xx]);
                    let o = (yy * w + xx) * 4;
                    assert_eq!((got[o], got[o + 1], got[o + 2], got[o + 3]), (er, eg, eb, ea), "mismatch at ({xx},{yy}) for {w}x{h} alpha={alpha}");
                }
            }
        }
    }
}
