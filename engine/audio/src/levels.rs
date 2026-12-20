//! Priority groups and how loud a source is: prioritygroups.2da, the volume sliders, and the
//! level formulas of CExoSoundSourceInternal::SetVolume, the streaming volume
//! and the positional stream panner., "Levels".

use tsl_formats::twoda::TwoDA;

/// The priority groups the client code uses (rows of prioritygroups.2da).
pub mod group {
    pub const MUSIC_STINGERS: u8 = 1;
    pub const STREAMS_MUSIC: u8 = 2;
    pub const LOOPING_AREAWIDE_AMBIENTS: u8 = 4;
    pub const LOOPING_POSITIONAL_AMBIENTS: u8 = 5;
    pub const LARGE_CREATURE_FOOTSTEPS: u8 = 18;
    pub const PLAYER_FOOTSTEPS: u8 = 19;
    pub const MEDIUM_AND_SMALL_CREATURE_FOOTSTEPS: u8 = 20;
    pub const SINGLE_SHOT_GLOBAL: u8 = 21;
    pub const SINGLE_SHOT_POSITIONAL: u8 = 22;
    /// maps a group past the table's end to row 23 ("Default").
    pub const DEFAULT: u8 = 23;
}

/// A row of prioritygroups.2da as CExoSoundInternal::LoadPriorityGroups reads it
/// into its 0x18-byte entries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PriorityGroup {
    /// "Interrupt": a full group stops one of its sounds for a new one.
    pub interrupt: bool,
    /// "MaxPlaying".
    pub max_playing: u8,
    /// "Priority".
    pub priority: u8,
    /// "Volume_PC".
    pub volume: u8,
    /// Where the volume starts falling: the
    /// "MaxVolumeDist_PC" column (the distance the volume is greatest up to).
    pub min_distance: f32,
    /// Where it reaches nothing: "MinVolumeDist_PC". Both are
    /// read only when both cells are set.
    pub max_distance: f32,
    /// "PlaybackVariance", clamped to 0..1.
    pub playback_variance: f32,
    /// "FadeTime".
    pub fade_time: u16,
}

impl Default for PriorityGroup {
    /// the entries' constructor: the fields the table leaves empty ("****") keep
    /// these (Streams_Music's MaxPlaying and Interrupt among them).
    fn default() -> Self {
        PriorityGroup { interrupt: true, max_playing: 0xff, priority: 0, volume: 0x7f, max_distance: 20.0, min_distance: 10.0, playback_variance: 0.0, fade_time: 0 }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PriorityGroups {
    pub rows: Vec<PriorityGroup>,
}

impl PriorityGroups {
    pub fn from_2da(t: &TwoDA) -> PriorityGroups {
        let int = |row: usize, col: &str| t.get(row, col).map(|v| tsl_world::crt::scan_int(v.as_bytes(), false).unwrap_or(0));
        let float = |row: usize, col: &str| t.get(row, col).map(|v| tsl_world::crt::scan_float(v.as_bytes()).unwrap_or(0.0));
        // The count is kept in a byte: a table of 256 rows or more is read as its count modulo 256.
        let rows = (0..t.rows() & 0xff)
            .map(|row| {
                let mut g = PriorityGroup::default();
                if let Some(v) = int(row, "Priority") {
                    g.priority = v as u8;
                }
                if let Some(v) = int(row, "Volume_PC") {
                    g.volume = v as u8;
                }
                if let Some(v) = int(row, "MaxPlaying") {
                    g.max_playing = v as u8;
                }
                if let Some(v) = int(row, "Interrupt") {
                    g.interrupt = v != 0;
                }
                if let Some(v) = int(row, "FadeTime") {
                    g.fade_time = v as u16;
                }
                if let (Some(full_to), Some(silent_at)) = (float(row, "MaxVolumeDist_PC"), float(row, "MinVolumeDist_PC")) {
                    g.min_distance = full_to;
                    g.max_distance = silent_at;
                }
                if let Some(v) = float(row, "PlaybackVariance") {
                    g.playback_variance = v.clamp(0.0, 1.0);
                }
                g
            })
            .collect();
        PriorityGroups { rows }
    }

    /// : the group's entry, a group past the table's end taking row 23.
    pub fn get(&self, group: u8) -> PriorityGroup {
        self.rows.get(PriorityGroups::row_of(group, self.rows.len())).copied().unwrap_or_default()
    }

    /// row for `group` in a table of `rows` rows.
    pub fn row_of(group: u8, rows: usize) -> usize {
        if (group as usize) < rows { group as usize } else { group::DEFAULT as usize }
    }
}

/// Which options slider scales a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slider {
    /// Groups 8, 9, 16, 17 and 26: chat, creature vocalisations, bark bubbles.
    Voice,
    /// Everything else.
    Effects,
    /// Groups 1 and 2: stingers and music.
    Music,
}

pub fn slider_type(group: u8) -> Slider {
    match group {
        8 | 9 | 16 | 17 | 26 => Slider::Voice,
        1 | 2 => Slider::Music,
        _ => Slider::Effects,
    }
}

/// The volume sliders (swkotor2.ini [Sound Options], 0..100, as fractions) and the 2D/3D bias.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sliders {
    pub music: f32,
    pub voice: f32,
    pub effects: f32,
    /// "2D3D Bias": above 1 lowers 2D samples by 2 - bias, below 1 lowers 3D samples by bias.
    pub bias: f32,
}

impl Default for Sliders {
    fn default() -> Self {
        Sliders { music: 1.0, voice: 1.0, effects: 1.0, bias: 1.0 }
    }
}

impl Sliders {
    pub fn get(&self, slider: Slider) -> f32 {
        match slider {
            Slider::Voice => self.voice,
            Slider::Effects => self.effects,
            Slider::Music => self.music,
        }
    }

    /// swkotor2.ini's "Music Volume", "Voiceover Volume", "Sound Effects Volume" and
    /// "2D3D Bias" (CClientOptions reads the first three as bytes; the sound engine's sliders
    /// are taken here as value / 100).
    pub fn from_ini(text: &str) -> Sliders {
        let mut s = Sliders::default();
        let mut section = String::new();
        for line in text.lines().map(str::trim) {
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = name.to_string();
                continue;
            }
            if !section.eq_ignore_ascii_case("Sound Options") {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            let Ok(v) = value.trim().parse::<f32>() else { continue };
            match key.trim().to_ascii_lowercase().as_str() {
                "music volume" => s.music = (v / 100.0).clamp(0.0, 1.0),
                "voiceover volume" => s.voice = (v / 100.0).clamp(0.0, 1.0),
                "sound effects volume" => s.effects = (v / 100.0).clamp(0.0, 1.0),
                "2d3d bias" => s.bias = v,
                _ => {}
            }
        }
        s
    }
}

/// The level a sample's volume becomes in CExoSoundSourceInternal::SetVolume:
/// ftol(volume * scale * group volume / 127) (truncation, SSE ftol2).
pub fn sample_level(volume: u8, scale: f32, group_volume: u8) -> i32 {
    ((volume as f64 * scale as f64 * group_volume as f64) / 127.0) as i32
}

/// Whether the ambient scale reaches a source ( for samples, for
/// streams): the area-wide looping ambience (group 4) and, for samples, a 2D group-21 one-shot.
pub fn ambient_scaled(group: u8, two_d: bool) -> bool {
    group == group::LOOPING_AREAWIDE_AMBIENTS || (group == group::SINGLE_SHOT_GLOBAL && two_d)
}

/// A 2D sample's level for AIL_set_sample_volume_levels (both channels): level * slider / 127,
/// times 2 - bias when the bias is above 1.
pub fn sample_2d_volume(level: i32, slider: f32, bias: f32) -> f32 {
    let slider = if bias > 1.0 { ((2.0 - bias as f64) * slider as f64) as f32 } else { slider };
    ((level as f64 * slider as f64) / 127.0) as f32
}

/// A 3D sample's volume for AIL_set_sample_volume_pan: pow(slider * level / 127, 0.6), the
/// slider times the bias when that is below 1. Miles then applies the distance (miles_3d_gain).
pub fn sample_3d_volume(level: i32, slider: f32, bias: f32) -> f32 {
    let slider = if bias < 1.0 { slider * bias } else { slider };
    let x = ((slider as f64 * level as f64) / 127.0) as f32;
    (x as f64).powf(0.6000000238418579) as f32
}

/// A stream's volume for AIL_set_sample_volume_levels: ftol(volume * scale)
/// (scale 1 unless ambient_scaled), times group volume / 127 times the slider (times the
/// music duck, 1 here, for music and the looping ambience) / 127.
pub fn stream_volume(volume: u8, scale: f32, group_volume: u8, slider: f32) -> f32 {
    stream_volume_ducked(volume, scale, group_volume, slider, None)
}

/// level with CExoSoundInternal, the music duck (0.2 while a conversation
/// exists), on music (slider type 3) and groups 4 and 5: the factor (group volume / 127 times
/// the slider, stored as a float) times the duck, stored as a float again, then times the level
/// over 127.
pub fn stream_volume_ducked(volume: u8, scale: f32, group_volume: u8, slider: f32, duck: Option<f32>) -> f32 {
    let level = (volume as f64 * scale as f64) as i32;
    let mut factor = ((group_volume as f64 / 127.0) * slider as f64) as f32;
    if let Some(d) = duck {
        factor *= d;
    }
    ((level as f64 * factor as f64) / 127.0) as f32
}

/// Miles' 3D distance attenuation: full volume inside min, the
/// inverse-distance law beyond it (rolloff 1, CExoSoundInternal::Initialize's
/// AIL_set_3D_rolloff_factor), nothing beyond max (the game stops 3D samples out of range
/// CExoSoundSourceInternal::GetWithinRangeOfListener). An approximation of Miles: see
pub fn miles_3d_gain(distance: f32, min: f32, max: f32) -> f32 {
    if distance > max {
        return 0.0;
    }
    if distance <= min || min <= 0.0 {
        return 1.0;
    }
    min / (min + (distance - min))
}

/// The listener as CClientExoAppInternal::UpdateSoundEngine sets it: a position, and
/// the camera's forward (-zdir) and up (ydir).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Listener {
    pub position: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
}

impl Default for Listener {
    fn default() -> Self {
        Listener { position: [0.0; 3], forward: [0.0, 1.0, 0.0], up: [0.0, 0.0, 1.0] }
    }
}

/// UpdateSoundEngine's listener position in the follow camera: 75% of the way
/// from the camera to the party leader's head.
pub const LISTENER_TOWARD_LEADER: f32 = 0.75;

/// Vector::Normalize: the magnitude (vector_magnitude) at most 1e-9 makes (1, 0, 0); otherwise 1 / magnitude
/// is stored as a float and each component is multiplied by it (a double step stored as a float).
pub fn normalize(v: [f32; 3]) -> [f32; 3] {
    let m = magnitude(v);
    if (m as f64) <= 1e-9 {
        return [1.0, 0.0, 0.0];
    }
    let inverse = (1.0 / m as f64) as f32;
    v.map(|x| (x as f64 * inverse as f64) as f32)
}

/// Horizontal stereo pan and forward dot product for a source at `to` from the listener:
/// both the listener forward and direction-to-source are projected onto the horizontal XY plane
/// before normalizing so camera pitch or source elevation never inverts left and right.
/// In Z-up right-handed coordinates (`right = forward × up = (fy, -fx)`), `cross = dx * fy - dy * fx`
/// is negative to the listener's left (`pan -> 0.05`) and positive to the right (`pan -> 0.95`).
/// Returns `(pan, dot)`.
pub fn stream_pan(listener: &Listener, to: [f32; 3]) -> (f32, f32) {
    let dx_raw = to[0] - listener.position[0];
    let dy_raw = to[1] - listener.position[1];
    let fx_raw = listener.forward[0];
    let fy_raw = listener.forward[1];
    if (dx_raw * dx_raw + dy_raw * dy_raw) <= 1e-12 || (fx_raw * fx_raw + fy_raw * fy_raw) <= 1e-12 {
        return (0.5, 0.0);
    }
    let d = normalize([dx_raw, dy_raw, 0.0]);
    let f = normalize([fx_raw, fy_raw, 0.0]);
    let (fx, fy, dx, dy) = (f[0] as f64, f[1] as f64, d[0] as f64, d[1] as f64);
    let dot = (fx * dx + fy * dy).clamp(-1.0, 1.0) as f32;
    let right_sin = (dx * fy - dy * fx).clamp(-1.0, 1.0) as f32;
    let pan = (0.5 + 0.5 * right_sin).clamp(0.05, 0.95);
    (pan, dot)
}

/// volume for a positional stream of volume `base`:
/// beyond `min`, (max - d) / (max - min) * v (0 beyond `max`), 1/8 quieter at most behind the listener
/// ((dot / 8 + 1) * v), times 1 - occlusion, each a double step stored as a float; then pow(v, 0.6) clamped to
/// 0..1 (0.25 if v came out negative, 0 left as it is).
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub fn stream_positional_volume(base: f32, distance: f32, min: f32, max: f32, dot: f32, occlusion: f32) -> f32 {
    let mut v = base;
    if min < distance && max != min {
        // `fld d; fld max; fcompp; test ah, 5; jp`: 0 only when max < d (a NaN takes the ratio).
        v = if !(max < distance) { ((max as f64 - distance as f64) / (max as f64 - min as f64) * v as f64) as f32 } else { 0.0 };
    }
    if dot < -0.0 {
        v = ((dot as f64 / 8.0 + 1.0) * v as f64) as f32;
    }
    v = ((1.0 - occlusion as f64) * v as f64) as f32;
    if v < 0.0 {
        return 0.25;
    }
    if v == 0.0 {
        return 0.0;
    }
    ((v as f64).powf(0.6000000238418579) as f32).clamp(0.0, 1.0)
}

/// Constant-power stereo pan law for mono 3D samples and positional streams:
/// at `pan = 0.5` each channel gets `volume * cos(pi/4)` (~0.707, -3 dB) so mono panned SFX and
/// positional ambients preserve equal power across the stereo field instead of summing +3 dB louder
/// than stereo music streams.
pub fn pan_gains(volume: f32, pan: f32) -> (f32, f32) {
    let a = pan.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    (volume * a.cos(), volume * a.sin())
}

/// Vector::operator-= and vector_magnitude of the difference.
pub fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    magnitude([a[0] - b[0], a[1] - b[1], a[2] - b[2]])
}

/// vector_magnitude:, so z z + (y y + x x)
/// in doubles, stored as a float, then its root (the CRT's sqrt of the double) stored as a float.
pub fn magnitude(d: [f32; 3]) -> f32 {
    let (x, y, z) = (d[0] as f64, d[1] as f64, d[2] as f64);
    let sum = (z * z + (y * y + x * x)) as f32;
    (sum as f64).sqrt() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_volumes_and_sliders() {
        // Single_Shot_Global (115) at volume 127: level 115; sliders at 85%.
        assert_eq!(sample_level(127, 1.0, 115), 115);
        assert_eq!(sample_level(100, 1.0, 105), 82);
        let v = sample_2d_volume(115, 0.85, 1.0);
        assert!((v - 115.0 * 0.85 / 127.0).abs() < 1e-6);
        // A bias above 1 lowers 2D samples only.
        assert!((sample_2d_volume(127, 1.0, 1.5) - 0.5).abs() < 1e-6);
        assert_eq!(sample_3d_volume(127, 1.0, 1.5), 1.0);
        // Music: stream volume 127, Streams_Music 64.
        assert!((stream_volume(127, 1.0, 64, 1.0) - 64.0 / 127.0).abs() < 1e-6);
        assert_eq!(slider_type(group::STREAMS_MUSIC), Slider::Music);
        assert_eq!(slider_type(group::SINGLE_SHOT_POSITIONAL), Slider::Effects);
    }

    #[test]
    fn positional_stream_panning() {
        let l = Listener { position: [0.0; 3], forward: [0.0, 1.0, 0.0], up: [0.0, 0.0, 1.0] };
        // Ahead: centre. To the right (+x facing +y): right. To the left: left.
        assert_eq!(stream_pan(&l, [0.0, 5.0, 0.0]).0, 0.5);
        assert_eq!(stream_pan(&l, [5.0, 0.0, 0.0]).0, 0.95);
        assert_eq!(stream_pan(&l, [-5.0, 0.0, 0.0]).0, 0.05);
        // Behind: centre again, and up to 1/8 quieter.
        let (pan, dot) = stream_pan(&l, [0.0, -5.0, 0.0]);
        assert_eq!((pan, dot), (0.5, -1.0));
        let full = stream_positional_volume(0.5, 1.0, 3.0, 30.0, 1.0, 0.0);
        let behind = stream_positional_volume(0.5, 1.0, 3.0, 30.0, -1.0, 0.0);
        assert!((behind - (0.5f32 * 0.875).powf(0.6)).abs() < 1e-6 && full > behind);
        // Linear from min to max, nothing beyond.
        let half = stream_positional_volume(1.0, 16.5, 3.0, 30.0, 1.0, 0.0);
        assert!((half - 0.5f32.powf(0.6)).abs() < 1e-6);
        assert_eq!(stream_positional_volume(1.0, 31.0, 3.0, 30.0, 1.0, 0.0), 0.0);
    }

    #[test]
    fn pitched_camera_never_inverts_left_and_right_pan() {
        // Test every 15 degrees of camera yaw with a -25 degree follow-camera pitch and raised source.
        let pitch = (-25.0f32).to_radians();
        for yaw_deg in (0..360).step_by(15) {
            let yaw = (yaw_deg as f32).to_radians();
            let fwd = [yaw.cos() * pitch.cos(), yaw.sin() * pitch.cos(), pitch.sin()];
            let l = Listener { position: [10.0, -4.0, 2.5], forward: fwd, up: [0.0, 0.0, 1.0] };
            // Horizontal right = forward_xy x +Z = (sin(yaw), -cos(yaw)); left = (-sin(yaw), cos(yaw)).
            for offset_deg in [10.0f32, 30.0, 60.0, 90.0, 120.0, 150.0] {
                let left_ang = yaw + offset_deg.to_radians();
                let left_pos = [l.position[0] + left_ang.cos() * 8.0, l.position[1] + left_ang.sin() * 8.0, l.position[2] + 1.5];
                let (pan_l, _) = stream_pan(&l, left_pos);
                let (gl, gr) = pan_gains(1.0, pan_l);
                assert!(pan_l < 0.5 && gl > gr, "yaw={yaw_deg} left+{offset_deg}: pan={pan_l} gains=({gl},{gr})");

                let right_ang = yaw - offset_deg.to_radians();
                let right_pos = [l.position[0] + right_ang.cos() * 8.0, l.position[1] + right_ang.sin() * 8.0, l.position[2] - 1.0];
                let (pan_r, _) = stream_pan(&l, right_pos);
                let (gl, gr) = pan_gains(1.0, pan_r);
                assert!(pan_r > 0.5 && gr > gl, "yaw={yaw_deg} right-{offset_deg}: pan={pan_r} gains=({gl},{gr})");
            }
        }
    }

    #[test]
    fn the_install_table() {
        let Some(dir) = std::env::var_os("REDEMPTION_GAME_DIR").or_else(|| std::env::var_os("TSL_GAME_DIR")) else { return };
        let dir = std::path::PathBuf::from(dir);
        if !dir.join("chitin.key").is_file() {
            return;
        }
        let install = tsl_formats::Install::open(&dir).unwrap();
        let data = install.bif_resource("prioritygroups", tsl_formats::ResType::from_extension("2da").unwrap()).unwrap().unwrap();
        let groups = PriorityGroups::from_2da(&TwoDA::parse(&data).unwrap());
        let g = groups.get(group::SINGLE_SHOT_POSITIONAL);
        // MaxVolumeDist_PC 20 is where the volume starts to fall, MinVolumeDist_PC 30 where it ends.
        assert_eq!((g.volume, g.max_playing, g.interrupt, g.min_distance, g.max_distance), (105, 20, false, 20.0, 30.0));
        let g = groups.get(group::LOOPING_POSITIONAL_AMBIENTS);
        assert_eq!((g.volume, g.max_playing, g.interrupt, g.min_distance, g.max_distance, g.fade_time), (120, 10, true, 3.0, 30.0, 1000));
        // Past the end: Default.
        assert_eq!(groups.get(200).volume, 100);
        // Empty cells keep the constructor's values.
        let music = groups.get(group::STREAMS_MUSIC);
        assert_eq!((music.min_distance, music.max_distance, music.max_playing, music.interrupt), (10.0, 30.0, 255, true));
        assert_eq!((groups.get(group::SINGLE_SHOT_GLOBAL).min_distance, groups.get(group::SINGLE_SHOT_GLOBAL).max_distance), (10.0, 20.0));
    }
}
