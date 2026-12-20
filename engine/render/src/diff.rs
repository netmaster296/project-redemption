//! Image comparison helpers: per-channel mean absolute error, PSNR, block SSIM, a 4x4 region
//! table, an abs-diff heat map, and JSON parsing for scene metadata.

use std::path::Path;

use crate::camera::Camera;

/// An RGBA image, rows top first. Comparisons look at RGB only.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// Images past this side are refused (a corrupt header must not drive an allocation).
const MAX_SIDE: usize = 16384;

impl Image {
    pub fn new(width: usize, height: usize, rgba: Vec<u8>) -> Result<Image, String> {
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return Err(format!("image size {width}x{height} out of range"));
        }
        if rgba.len() != width * height * 4 {
            return Err(format!("image {width}x{height} needs {} bytes, has {}", width * height * 4, rgba.len()));
        }
        Ok(Image { width, height, rgba })
    }

    /// A flat colour.
    pub fn filled(width: usize, height: usize, rgb: [u8; 3]) -> Image {
        let mut rgba = Vec::with_capacity(width * height * 4);
        for _ in 0..width * height {
            rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
        Image { width, height, rgba }
    }

    pub fn px(&self, x: usize, y: usize) -> [u8; 3] {
        let o = (y * self.width + x) * 4;
        [self.rgba[o], self.rgba[o + 1], self.rgba[o + 2]]
    }

    pub fn set(&mut self, x: usize, y: usize, rgb: [u8; 3]) {
        let o = (y * self.width + x) * 4;
        self.rgba[o..o + 3].copy_from_slice(&rgb);
        self.rgba[o + 3] = 255;
    }

    /// A .tga (the game's captures and Screen.tga) or a .png.
    pub fn load(path: &Path) -> Result<Image, String> {
        let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if ext == "tga" {
            let (w, h, rgba) = crate::snapshot::read_tga(&data).ok_or_else(|| format!("{}: not a TGA the loader reads (types 2 and 10, 24 or 32 bits)", path.display()))?;
            Image::new(w as usize, h as usize, rgba)
        } else {
            decode_png(&data).map_err(|e| format!("{}: {e}", path.display()))
        }
    }

    pub fn save_png(&self, path: &Path) -> Result<(), String> {
        let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&self.rgba).map_err(|e| e.to_string())
    }
}

fn decode_png(data: &[u8]) -> Result<Image, String> {
    let decoder = png::Decoder::new(std::io::Cursor::new(data));
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let size = reader.output_buffer_size().ok_or("png too large")?;
    let mut buf = vec![0u8; size];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let (w, h) = (info.width as usize, info.height as usize);
    if info.bit_depth != png::BitDepth::Eight {
        return Err(format!("png bit depth {:?} (8 wanted)", info.bit_depth));
    }
    let src = &buf[..info.buffer_size()];
    let mut rgba = Vec::with_capacity(w * h * 4);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(src),
        png::ColorType::Rgb => src.chunks_exact(3).for_each(|p| rgba.extend_from_slice(&[p[0], p[1], p[2], 255])),
        png::ColorType::Grayscale => src.iter().for_each(|&g| rgba.extend_from_slice(&[g, g, g, 255])),
        png::ColorType::GrayscaleAlpha => src.chunks_exact(2).for_each(|p| rgba.extend_from_slice(&[p[0], p[0], p[0], p[1]])),
        other => return Err(format!("png colour type {other:?} not supported")),
    }
    Image::new(w, h, rgba)
}

/// Area-average resampling to `width` x `height` (each destination pixel is the average of the
/// source it covers, fractions weighted; enlarging repeats pixels). What the game's own
/// 256 x 256 squeeze does is `snapshot::screen_tga`; this is for putting two images the same
/// size before comparing.
pub fn resize(src: &Image, width: usize, height: usize) -> Result<Image, String> {
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err(format!("resize to {width}x{height} out of range"));
    }
    if src.width == width && src.height == height {
        return Ok(src.clone());
    }
    let weights = |from: usize, to: usize| -> Vec<Vec<(usize, f64)>> {
        (0..to)
            .map(|i| {
                let (a, b) = (i as f64 * from as f64 / to as f64, (i + 1) as f64 * from as f64 / to as f64);
                let mut v = Vec::new();
                for s in (a.floor() as usize)..(b.ceil() as usize).min(from) {
                    let w = (b.min(s as f64 + 1.0) - a.max(s as f64)).max(0.0);
                    if w > 0.0 {
                        v.push((s, w));
                    }
                }
                v
            })
            .collect()
    };
    let (wx, wy) = (weights(src.width, width), weights(src.height, height));
    let mut out = Vec::with_capacity(width * height * 4);
    for ys in &wy {
        for xs in &wx {
            let (mut sum, mut total) = ([0f64; 3], 0f64);
            for &(sy, w1) in ys {
                for &(sx, w2) in xs {
                    let p = src.px(sx, sy);
                    let w = w1 * w2;
                    for c in 0..3 {
                        sum[c] += f64::from(p[c]) * w;
                    }
                    total += w;
                }
            }
            for s in sum {
                out.push((s / total).round().clamp(0.0, 255.0) as u8);
            }
            out.push(255);
        }
    }
    Image::new(width, height, out)
}

/// One cell of the 4 x 4 table: the cell's mean colour in each image and its mean abs error.
#[derive(Clone, Debug)]
pub struct Region {
    pub game: [f64; 3],
    pub view: [f64; 3],
    pub mae: f64,
}

#[derive(Clone, Debug)]
pub struct Metrics {
    /// Mean absolute error per channel, 0..255.
    pub mae: [f64; 3],
    /// The three channels averaged.
    pub mae_mean: f64,
    pub rmse: f64,
    /// 10 log10(255^2 / mean squared error); infinite for identical images.
    pub psnr: f64,
    /// Mean of the 8 x 8 non-overlapping blocks' SSIM on luma (1 = identical).
    pub ssim: f64,
    /// The worst block.
    pub ssim_min: f64,
    /// Row-major, 4 rows of 4.
    pub regions: Vec<Region>,
}

pub const GRID: usize = 4;
pub const SSIM_BLOCK: usize = 8;

fn luma(p: [u8; 3]) -> f64 {
    0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2])
}

/// `game` against `view`, same size. The region table's cell edges are the image divided in
/// four (the last cell takes the remainder).
pub fn compare(game: &Image, view: &Image) -> Result<Metrics, String> {
    if (game.width, game.height) != (view.width, view.height) {
        return Err(format!("sizes differ: {}x{} against {}x{}", game.width, game.height, view.width, view.height));
    }
    if game.width < SSIM_BLOCK || game.height < SSIM_BLOCK || game.width < GRID || game.height < GRID {
        return Err("images smaller than 8x8".into());
    }
    let (w, h) = (game.width, game.height);
    let mut abs = [0f64; 3];
    let mut sq = 0f64;
    let mut cells = vec![([0f64; 3], [0f64; 3], 0f64, 0usize); GRID * GRID];
    for y in 0..h {
        for x in 0..w {
            let (a, b) = (game.px(x, y), view.px(x, y));
            let cell = &mut cells[(y * GRID / h) * GRID + x * GRID / w];
            for c in 0..3 {
                let d = (f64::from(a[c]) - f64::from(b[c])).abs();
                abs[c] += d;
                sq += d * d;
                cell.0[c] += f64::from(a[c]);
                cell.1[c] += f64::from(b[c]);
                cell.2 += d;
            }
            cell.3 += 1;
        }
    }
    let n = (w * h) as f64;
    let mae = [abs[0] / n, abs[1] / n, abs[2] / n];
    let mse = sq / (n * 3.0);
    let psnr = if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0f64 * 255.0 / mse).log10() };
    let regions = cells
        .iter()
        .map(|(a, b, d, k)| {
            let k = (*k).max(1) as f64;
            Region { game: [a[0] / k, a[1] / k, a[2] / k], view: [b[0] / k, b[1] / k, b[2] / k], mae: d / (k * 3.0) }
        })
        .collect();
    let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
    let (mut total, mut worst, mut blocks) = (0f64, 1f64, 0usize);
    for by in 0..h / SSIM_BLOCK {
        for bx in 0..w / SSIM_BLOCK {
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0f64, 0f64, 0f64, 0f64, 0f64);
            for y in by * SSIM_BLOCK..(by + 1) * SSIM_BLOCK {
                for x in bx * SSIM_BLOCK..(bx + 1) * SSIM_BLOCK {
                    let (a, b) = (luma(game.px(x, y)), luma(view.px(x, y)));
                    sa += a;
                    sb += b;
                    saa += a * a;
                    sbb += b * b;
                    sab += a * b;
                }
            }
            let k = (SSIM_BLOCK * SSIM_BLOCK) as f64;
            let (ma, mb) = (sa / k, sb / k);
            let (va, vb, cov) = (saa / k - ma * ma, sbb / k - mb * mb, sab / k - ma * mb);
            let s = ((2.0 * ma * mb + c1) * (2.0 * cov + c2)) / ((ma * ma + mb * mb + c1) * (va + vb + c2));
            total += s;
            worst = worst.min(s);
            blocks += 1;
        }
    }
    Ok(Metrics { mae, mae_mean: (mae[0] + mae[1] + mae[2]) / 3.0, rmse: mse.sqrt(), psnr, ssim: total / blocks as f64, ssim_min: worst, regions })
}

impl Metrics {
    /// The region table: each cell "game mean / view mean (error)", as in 's
    /// hand comparisons.
    pub fn region_table(&self) -> String {
        let mut s = String::new();
        for row in 0..GRID {
            for col in 0..GRID {
                let r = &self.regions[row * GRID + col];
                s += &format!(
                    "  [{:3.0},{:3.0},{:3.0}]/[{:3.0},{:3.0},{:3.0}] e{:5.1}",
                    r.game[0], r.game[1], r.game[2], r.view[0], r.view[1], r.view[2], r.mae
                );
            }
            s.push('\n');
        }
        s
    }

    pub fn worst_region(&self) -> f64 {
        self.regions.iter().map(|r| r.mae).fold(0.0, f64::max)
    }

    /// One line: the numbers a summary table keeps.
    pub fn summary(&self) -> String {
        format!(
            "mae {:.2} (r {:.2} g {:.2} b {:.2}) psnr {} ssim {:.3} (worst block {:.3}) worst region {:.2}",
            self.mae_mean,
            self.mae[0],
            self.mae[1],
            self.mae[2],
            fmt_psnr(self.psnr),
            self.ssim,
            self.ssim_min,
            self.worst_region()
        )
    }
}

pub fn fmt_psnr(p: f64) -> String {
    if p.is_infinite() { "inf".into() } else { format!("{p:.2}") }
}

/// The abs-diff heat map: the mean absolute channel difference times `gain` (1 = 0..255 over
/// the whole ramp) through black, blue, magenta, red, yellow, white.
pub fn heat_map(game: &Image, view: &Image, gain: f64) -> Result<Image, String> {
    if (game.width, game.height) != (view.width, view.height) {
        return Err("heat map: sizes differ".into());
    }
    const RAMP: [[f64; 3]; 6] = [[0.0, 0.0, 0.0], [0.0, 0.0, 255.0], [200.0, 0.0, 200.0], [255.0, 0.0, 0.0], [255.0, 255.0, 0.0], [255.0, 255.0, 255.0]];
    let mut out = Image::filled(game.width, game.height, [0, 0, 0]);
    for y in 0..game.height {
        for x in 0..game.width {
            let (a, b) = (game.px(x, y), view.px(x, y));
            let d = (0..3).map(|c| (f64::from(a[c]) - f64::from(b[c])).abs()).sum::<f64>() / 3.0;
            let t = (d / 255.0 * gain).clamp(0.0, 1.0) * (RAMP.len() - 1) as f64;
            let i = (t.floor() as usize).min(RAMP.len() - 2);
            let f = t - i as f64;
            let mut rgb = [0u8; 3];
            for c in 0..3 {
                rgb[c] = (RAMP[i][c] + (RAMP[i + 1][c] - RAMP[i][c]) * f).round() as u8;
            }
            out.set(x, y, rgb);
        }
    }
    Ok(out)
}

/// Images side by side (same height), a few pixels apart: game | view | heat.
pub fn side_by_side(images: &[&Image]) -> Result<Image, String> {
    let h = images.iter().map(|i| i.height).max().ok_or("no images")?;
    let gap = 4;
    let w: usize = images.iter().map(|i| i.width).sum::<usize>() + gap * (images.len() - 1);
    let mut out = Image::filled(w, h, [32, 32, 32]);
    let mut x0 = 0;
    for img in images {
        for y in 0..img.height {
            for x in 0..img.width {
                out.set(x0 + x, y, img.px(x, y));
            }
        }
        x0 += img.width + gap;
    }
    Ok(out)
}

// ---- thresholds ----

/// What a scenario's comparison has to meet; a missing limit is not checked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Limits {
    pub max_mae: Option<f64>,
    pub min_psnr: Option<f64>,
    pub min_ssim: Option<f64>,
    pub max_region_mae: Option<f64>,
    /// `informational = 1`: the scenario's picture holds content the static save can't (runtime-spawned
    /// fighters, blades, particles, opening doors, a moving player), so the numbers are reported but
    /// never fail the run.
    pub informational: bool,
}

impl Limits {
    pub fn check(&self, m: &Metrics) -> Vec<String> {
        let mut bad = Vec::new();
        if let Some(l) = self.max_mae
            && m.mae_mean > l
        {
            bad.push(format!("mae {:.2} > {l}", m.mae_mean));
        }
        if let Some(l) = self.min_psnr
            && m.psnr < l
        {
            bad.push(format!("psnr {} < {l}", fmt_psnr(m.psnr)));
        }
        if let Some(l) = self.min_ssim
            && m.ssim < l
        {
            bad.push(format!("ssim {:.3} < {l}", m.ssim));
        }
        if let Some(l) = self.max_region_mae
            && m.worst_region() > l
        {
            bad.push(format!("worst region {:.2} > {l}", m.worst_region()));
        }
        bad
    }
}

/// The thresholds file: `[scenario]` sections of `key = value` (max_mae, min_psnr, min_ssim,
/// max_region_mae), `#` comments; the `[default]` section fills in what a scenario leaves out.
/// A scenario with no section gets the default alone; unknown keys are an error (a typo must
/// not silently loosen a check).
pub fn limits_for(text: &str, scenario: &str) -> Result<Limits, String> {
    let (mut default, mut own) = (Limits::default(), Limits::default());
    let known = |k: &str| matches!(k, "max_mae" | "min_psnr" | "min_ssim" | "max_region_mae" | "informational");
    let mut section = String::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.trim().to_string();
            continue;
        }
        let (key, value) = line.split_once('=').ok_or_else(|| format!("thresholds line {}: expected key = value", n + 1))?;
        let value: f64 = value.trim().parse().map_err(|_| format!("thresholds line {}: {value:?} is not a number", n + 1))?;
        let target = if section == "default" {
            &mut default
        } else if section == scenario {
            &mut own
        } else {
            // Still validate the key.
            if !known(key.trim()) {
                return Err(format!("thresholds line {}: unknown key {:?}", n + 1, key.trim()));
            }
            continue;
        };
        match key.trim() {
            "max_mae" => target.max_mae = Some(value),
            "min_psnr" => target.min_psnr = Some(value),
            "min_ssim" => target.min_ssim = Some(value),
            "max_region_mae" => target.max_region_mae = Some(value),
            "informational" => target.informational = value != 0.0,
            other => return Err(format!("thresholds line {}: unknown key {other:?}", n + 1)),
        }
    }
    Ok(Limits {
        max_mae: own.max_mae.or(default.max_mae),
        min_psnr: own.min_psnr.or(default.min_psnr),
        min_ssim: own.min_ssim.or(default.min_ssim),
        max_region_mae: own.max_region_mae.or(default.max_region_mae),
        informational: own.informational,
    })
}

// ---- JSON (just enough for the capture sidecar) ----

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn parse(text: &str) -> Result<Json, String> {
        let mut p = Parser { s: text.as_bytes(), i: 0, depth: 0 };
        let v = p.value()?;
        p.ws();
        if p.i != p.s.len() {
            return Err(format!("trailing characters at byte {}", p.i));
        }
        Ok(v)
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(v) => v.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn f64(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }

    pub fn str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    depth: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: u8) -> Result<(), String> {
        self.ws();
        if self.s.get(self.i) == Some(&c) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("expected {:?} at byte {}", c as char, self.i))
        }
    }

    fn literal(&mut self, word: &str, v: Json) -> Result<Json, String> {
        if self.s[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(v)
        } else {
            Err(format!("bad literal at byte {}", self.i))
        }
    }

    fn value(&mut self) -> Result<Json, String> {
        self.ws();
        self.depth += 1;
        if self.depth > 32 {
            return Err("nested too deep".into());
        }
        let v = match self.s.get(self.i).copied() {
            Some(b'{') => {
                self.i += 1;
                let mut fields = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&b'}') {
                    self.i += 1;
                } else {
                    loop {
                        self.ws();
                        let Json::Str(k) = self.string()? else { unreachable!() };
                        self.eat(b':')?;
                        fields.push((k, self.value()?));
                        self.ws();
                        match self.s.get(self.i) {
                            Some(b',') => self.i += 1,
                            Some(b'}') => {
                                self.i += 1;
                                break;
                            }
                            _ => return Err(format!("expected , or }} at byte {}", self.i)),
                        }
                    }
                }
                Json::Obj(fields)
            }
            Some(b'[') => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&b']') {
                    self.i += 1;
                } else {
                    loop {
                        items.push(self.value()?);
                        self.ws();
                        match self.s.get(self.i) {
                            Some(b',') => self.i += 1,
                            Some(b']') => {
                                self.i += 1;
                                break;
                            }
                            _ => return Err(format!("expected , or ] at byte {}", self.i)),
                        }
                    }
                }
                Json::Arr(items)
            }
            Some(b'"') => self.string()?,
            Some(b't') => self.literal("true", Json::Bool(true))?,
            Some(b'f') => self.literal("false", Json::Bool(false))?,
            Some(b'n') => self.literal("null", Json::Null)?,
            Some(c) if c == b'-' || c.is_ascii_digit() => {
                let start = self.i;
                while self.i < self.s.len() && matches!(self.s[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                    self.i += 1;
                }
                let t = std::str::from_utf8(&self.s[start..self.i]).map_err(|e| e.to_string())?;
                Json::Num(t.parse().map_err(|_| format!("bad number {t:?}"))?)
            }
            // The DLL writes non-finite floats as nan/inf by accident: refuse them clearly.
            _ => return Err(format!("unexpected input at byte {}", self.i)),
        };
        self.depth -= 1;
        Ok(v)
    }

    fn string(&mut self) -> Result<Json, String> {
        self.eat(b'"')?;
        let mut out = Vec::new();
        loop {
            match self.s.get(self.i).copied() {
                None => return Err("unterminated string".into()),
                Some(b'"') => {
                    self.i += 1;
                    break;
                }
                Some(b'\\') => {
                    let c = *self.s.get(self.i + 1).ok_or("bad escape")?;
                    self.i += 2;
                    out.push(match c {
                        b'n' => b'\n',
                        b't' => b'\t',
                        b'r' => b'\r',
                        b'b' | b'f' => b' ',
                        b'"' | b'\\' | b'/' => c,
                        b'u' => {
                            // Only ASCII escapes matter in a sidecar.
                            let hex = self.s.get(self.i..self.i + 4).ok_or("bad \\u")?;
                            let n = u32::from_str_radix(std::str::from_utf8(hex).map_err(|e| e.to_string())?, 16).map_err(|e| e.to_string())?;
                            self.i += 4;
                            if n < 128 { n as u8 } else { b'?' }
                        }
                        _ => return Err("bad escape".into()),
                    });
                }
                Some(c) => {
                    out.push(c);
                    self.i += 1;
                }
            }
        }
        Ok(Json::Str(String::from_utf8_lossy(&out).into_owned()))
    }
}

// ---- the capture sidecar ----

/// A game capture's sidecar.
#[derive(Clone, Debug, PartialEq)]
pub struct Capture {
    pub module: String,
    pub area: String,
    pub ms: u64,
    pub frame: u64,
    pub width: usize,
    pub height: usize,
    /// "x,y,z,w,qx,qy,qz" exactly as `--game-camera` takes it.
    pub game_camera: String,
    pub fov_y: f64,
    pub near: f64,
    pub far: f64,
    pub pre_brightness: bool,
    /// x, y, z, facing, when the sidecar has the player.
    pub player: Option<[f64; 4]>,
}

impl Capture {
    pub fn parse(text: &str) -> Result<Capture, String> {
        let j = Json::parse(text)?;
        let num = |k: &str| -> Result<f64, String> {
            let v = j.get(k).and_then(Json::f64).ok_or_else(|| format!("sidecar: missing number {k:?}"))?;
            if v.is_finite() { Ok(v) } else { Err(format!("sidecar: {k} is not finite")) }
        };
        let text_of = |k: &str| -> Result<String, String> { j.get(k).and_then(Json::str).map(str::to_string).ok_or_else(|| format!("sidecar: missing string {k:?}")) };
        let game_camera = text_of("game_camera")?;
        let nums: Vec<f64> = game_camera.split(',').map(|n| n.trim().parse::<f64>()).collect::<Result<_, _>>().map_err(|_| format!("sidecar: game_camera {game_camera:?} is not seven numbers"))?;
        if nums.len() != 7 || nums.iter().any(|n| !n.is_finite()) {
            return Err(format!("sidecar: game_camera {game_camera:?} is not seven finite numbers"));
        }
        // A quaternion of length 0 is no orientation.
        if nums[3..].iter().map(|n| n * n).sum::<f64>() < 1e-6 {
            return Err("sidecar: game_camera quaternion is zero".into());
        }
        let (width, height) = (num("width")?, num("height")?);
        if !(1.0..=MAX_SIDE as f64).contains(&width) || !(1.0..=MAX_SIDE as f64).contains(&height) {
            return Err(format!("sidecar: size {width}x{height} out of range"));
        }
        let fov_y = num("fov_y_degrees")?;
        if !(1.0..170.0).contains(&fov_y) {
            return Err(format!("sidecar: fov {fov_y} out of range"));
        }
        let player = j.get("player").and_then(|p| {
            let pos = match p.get("position")? {
                Json::Arr(a) if a.len() == 3 => [a[0].f64()?, a[1].f64()?, a[2].f64()?],
                _ => return None,
            };
            Some([pos[0], pos[1], pos[2], p.get("facing")?.f64()?])
        });
        Ok(Capture {
            module: text_of("module")?,
            area: text_of("area").unwrap_or_default(),
            ms: num("ms")? as u64,
            frame: num("frame").unwrap_or(0.0) as u64,
            width: width as usize,
            height: height as usize,
            game_camera,
            fov_y,
            near: num("near")?,
            far: num("far")?,
            pre_brightness: !matches!(j.get("pre_brightness"), Some(Json::Bool(false))),
            player,
        })
    }

    /// The sidecar text for a camera (tools/capture.sh's dry run and the tests): the
    /// quaternion is the one `Camera::orientation` gives, written w, x, y, z.
    pub fn sidecar_for(module: &str, ms: u64, width: usize, height: usize, camera: &Camera) -> String {
        let q = camera.orientation();
        format!(
            "{{\"module\": \"{module}\", \"area\": \"\", \"ms\": {ms}, \"frame\": 0, \"width\": {width}, \"height\": {height}, \"game_camera\": \"{:.6},{:.6},{:.6},{:.8},{:.8},{:.8},{:.8}\", \"fov_y_degrees\": {}, \"near\": {}, \"far\": {}, \"pre_brightness\": true, \"player\": {{\"id\": \"0x0\", \"position\": [0, 0, 0], \"facing\": 0}}}}",
            camera.position.x, camera.position.y, camera.position.z, q.w, q.x, q.y, q.z, camera.fov, camera.near, camera.far
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    /// A textured test image: gradients plus a checker, so shifts and tints show.
    fn texture(w: usize, h: usize) -> Image {
        let mut img = Image::filled(w, h, [0, 0, 0]);
        for y in 0..h {
            for x in 0..w {
                let check = if (x / 5 + y / 7) % 2 == 0 { 40 } else { 0 };
                img.set(x, y, [(x * 255 / w) as u8, (y * 255 / h) as u8, (60 + check + (x * y) % 37) as u8]);
            }
        }
        img
    }

    #[test]
    fn identical_images_have_no_error() {
        let a = texture(64, 48);
        let m = compare(&a, &a.clone()).unwrap();
        assert_eq!(m.mae, [0.0; 3]);
        assert_eq!(m.rmse, 0.0);
        assert!(m.psnr.is_infinite());
        assert!((m.ssim - 1.0).abs() < 1e-12 && (m.ssim_min - 1.0).abs() < 1e-12);
        assert!(m.regions.iter().all(|r| r.mae == 0.0));
        assert!(Limits { max_mae: Some(0.0), min_psnr: Some(100.0), min_ssim: Some(0.9999), max_region_mae: Some(0.0), informational: false }.check(&m).is_empty());
    }

    #[test]
    fn a_tint_is_found_in_the_channel_it_touches() {
        let a = texture(64, 48);
        let mut b = a.clone();
        for y in 0..48 {
            for x in 0..64 {
                let mut p = b.px(x, y);
                p[0] = p[0].saturating_add(20);
                b.set(x, y, p);
            }
        }
        // Red rose by 20 wherever it was below 236 (the clamp at 255 takes a little off).
        let m = compare(&a, &b).unwrap();
        assert!(m.mae[0] > 15.0 && m.mae[0] <= 20.0, "red {}", m.mae[0]);
        assert_eq!((m.mae[1], m.mae[2]), (0.0, 0.0));
        assert!(m.psnr < 30.0 && m.psnr.is_finite());
        // Structure is kept (the gradient moved, the texture did not): SSIM stays high, the error doesn't.
        assert!(m.ssim > 0.9, "ssim {}", m.ssim);
        let bad = Limits { max_mae: Some(2.0), ..Limits::default() }.check(&m);
        assert_eq!(bad.len(), 1, "{bad:?}");
    }

    #[test]
    fn a_shift_is_found() {
        let a = texture(64, 48);
        let mut b = Image::filled(64, 48, [0, 0, 0]);
        for y in 0..48 {
            for x in 0..64 {
                b.set(x, y, a.px((x + 3).min(63), y));
            }
        }
        let m = compare(&a, &b).unwrap();
        assert!(m.mae_mean > 3.0, "mae {}", m.mae_mean);
        assert!(m.ssim < 0.97, "ssim {}", m.ssim);
        assert!(m.ssim_min < m.ssim);
        let bad = Limits { min_ssim: Some(0.95), max_mae: Some(1.0), ..Limits::default() }.check(&m);
        assert_eq!(bad.len(), 2, "{bad:?}");
    }

    #[test]
    fn only_the_changed_region_has_error() {
        let a = Image::filled(80, 40, [100, 100, 100]);
        let mut b = a.clone();
        // Row 1, column 2 of the 4 x 4 grid: x 40..60, y 10..20.
        for y in 10..20 {
            for x in 40..60 {
                b.set(x, y, [130, 100, 70]);
            }
        }
        let m = compare(&a, &b).unwrap();
        for (i, r) in m.regions.iter().enumerate() {
            if i == 6 {
                assert!((r.mae - 20.0).abs() < 1e-9 && r.view == [130.0, 100.0, 70.0] && r.game == [100.0; 3], "{r:?}");
            } else {
                assert_eq!(r.mae, 0.0, "region {i}");
            }
        }
        assert!((m.worst_region() - 20.0).abs() < 1e-9);
    }

    #[test]
    fn psnr_matches_the_formula() {
        let a = Image::filled(16, 16, [10, 10, 10]);
        let b = Image::filled(16, 16, [20, 20, 20]);
        let m = compare(&a, &b).unwrap();
        assert!((m.psnr - 10.0 * (255.0f64 * 255.0 / 100.0).log10()).abs() < 1e-9);
        assert_eq!(m.rmse, 10.0);
        // Different sizes are refused, not compared.
        assert!(compare(&a, &Image::filled(8, 8, [0; 3])).is_err());
    }

    #[test]
    fn heat_map_is_black_where_equal_and_bright_where_not() {
        let a = Image::filled(16, 16, [50, 50, 50]);
        let mut b = a.clone();
        b.set(3, 3, [250, 250, 250]);
        let h = heat_map(&a, &b, 1.0).unwrap();
        assert_eq!(h.px(0, 0), [0, 0, 0]);
        assert!(h.px(3, 3).iter().map(|&c| u32::from(c)).sum::<u32>() > 400, "{:?}", h.px(3, 3));
    }

    #[test]
    fn resize_averages() {
        let mut a = Image::filled(4, 4, [0, 0, 0]);
        for y in 0..4 {
            for x in 2..4 {
                a.set(x, y, [200, 100, 0]);
            }
        }
        let r = resize(&a, 2, 2).unwrap();
        assert_eq!((r.px(0, 0), r.px(1, 0)), ([0, 0, 0], [200, 100, 0]));
        let one = resize(&a, 1, 1).unwrap();
        assert_eq!(one.px(0, 0), [100, 50, 0]);
        // Enlarging repeats; a non-integer ratio keeps the mean.
        let big = resize(&Image::filled(3, 3, [9, 9, 9]), 7, 5).unwrap();
        assert!(big.rgba.chunks(4).all(|p| p[..3] == [9, 9, 9]));
        assert!(resize(&a, 0, 4).is_err());
    }

    #[test]
    fn png_round_trip() {
        let a = texture(33, 17);
        let dir = std::env::temp_dir().join(format!("tsl-diff-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.png");
        a.save_png(&path).unwrap();
        let b = Image::load(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(a.width, b.width);
        assert_eq!(a.rgba, b.rgba);
    }

    #[test]
    fn thresholds_fall_back_to_the_default() {
        let text = "# c\n[default]\nmax_mae = 12\nmin_ssim = 0.5 # tail\n[grass]\nmax_mae = 20\n";
        let g = limits_for(text, "grass").unwrap();
        assert_eq!((g.max_mae, g.min_ssim, g.min_psnr), (Some(20.0), Some(0.5), None));
        let o = limits_for(text, "other").unwrap();
        assert_eq!(o.max_mae, Some(12.0));
        assert!(limits_for("[x]\nmax_mea = 1\n", "y").is_err(), "typos are errors even in other sections");
        assert!(limits_for("[x]\nmax_mae = lots\n", "x").is_err());
    }

    const SIDECAR: &str = r#"{"module": "201TEL", "area": "201tel", "ms": 3000, "frame": 412, "width": 1280, "height": 720,
      "game_camera": "-13.5,11.5,14.9,0.9,0.1,-0.2,0.35", "fov_y_degrees": 55.0, "near": 0.1, "far": 1000.0, "pre_brightness": true,
      "player": {"id": "0x7f000000", "position": [-13.57, 11.53, 13.14], "facing": 1.57}}"#;

    #[test]
    fn the_sidecar_parses_and_bad_ones_are_refused() {
        let c = Capture::parse(SIDECAR).unwrap();
        assert_eq!((c.module.as_str(), c.ms, c.frame, c.width, c.height), ("201TEL", 3000, 412, 1280, 720));
        assert_eq!(c.game_camera, "-13.5,11.5,14.9,0.9,0.1,-0.2,0.35");
        assert_eq!((c.fov_y, c.near, c.far, c.pre_brightness), (55.0, 0.1, 1000.0, true));
        assert_eq!(c.player, Some([-13.57, 11.53, 13.14, 1.57]));
        assert!(Capture::parse(&SIDECAR.replace("0.9,0.1,-0.2,0.35", "0,0,0,0")).is_err(), "zero quaternion");
        assert!(Capture::parse(&SIDECAR.replace("1280", "0")).is_err());
        assert!(Capture::parse(&SIDECAR.replace("55.0", "400")).is_err());
        assert!(Capture::parse(&SIDECAR.replace("-13.5,11.5,14.9,", "-13.5,11.5,")).is_err(), "six numbers");
        assert!(Capture::parse("{\"module\": ").is_err());
        assert!(Capture::parse(&SIDECAR.replace("true", "false")).unwrap().pre_brightness == false);
        // Deep nesting does not overflow the stack.
        assert!(Json::parse(&"[".repeat(1000)).is_err());
    }

    /// The game's order ( reads q[0] as the cosine of half the angle and q[1..3] as
    /// the axis; glRotatef's the negated angle about it, then glTranslatef's the
    /// negated position): the quaternion is (w, x, y, z), the modelview its inverse, and the
    /// camera looks down local -Z. Built here from that, independently of Camera::from_game.
    #[test]
    fn the_quaternion_order_is_w_x_y_z() {
        for (yaw, pitch) in [(100.0f32, 20.0f32), (-63.0, -10.0), (200.0, 35.0), (0.0, 0.0)] {
            let cam = Camera::new(Vec3::new(1.0, 2.0, 3.0), yaw, pitch);
            let q = cam.orientation();
            // The memory order: w first.
            let mem = [q.w, q.x, q.y, q.z];
            let angle = 2.0 * mem[0].clamp(-1.0, 1.0).acos();
            let axis = Vec3::new(mem[1], mem[2], mem[3]).normalize_or_zero();
            let model = if axis == Vec3::ZERO { glam::Mat3::IDENTITY } else { glam::Mat3::from_axis_angle(axis, angle) };
            // The modelview's rotation is the inverse; a point straight ahead in eye space (0,0,-1) is
            // the world direction model * (0,0,-1).
            let forward = model * Vec3::NEG_Z;
            assert!((forward - cam.forward()).length() < 1e-4, "yaw {yaw} pitch {pitch}: {forward} vs {}", cam.forward());
            // The flag's text round trip through the sidecar and --game-camera's constructor.
            let text = Capture::sidecar_for("X", 1, 64, 64, &cam);
            let c = Capture::parse(&text).unwrap();
            let v: Vec<f32> = c.game_camera.split(',').map(|n| n.parse().unwrap()).collect();
            let back = Camera::from_game(Vec3::new(v[0], v[1], v[2]), v[3], v[4], v[5], v[6]);
            assert!((back.forward() - cam.forward()).length() < 1e-4);
            assert!((back.position - cam.position).length() < 1e-5);
            // The wrong order (x first) must not give the same view for a general quaternion.
            if pitch != 0.0 {
                let wrong = Camera::from_game(Vec3::ZERO, v[4], v[5], v[6], v[3]);
                assert!((wrong.forward() - cam.forward()).length() > 1e-2, "x-first would match: the test cannot tell the orders apart");
            }
        }
    }
}
