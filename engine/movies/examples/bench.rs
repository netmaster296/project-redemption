//! Per-frame decode, YUV->RGBA, and audio timing benchmark for retail `.bik` movies.
//! Usage: `cargo run --release -p tsl-movies --example bench -- NAME...`
use std::time::Instant;

use tsl_movies::Stream;

fn pct(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = (((sorted.len() - 1) as f64) * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn main() {
    let game = std::env::var_os("TSL_GAME_DIR")
        .or_else(|| std::env::var_os("TSL_DIR"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(match option_env!("REDEMPTION_GAME_DIR") {
                Some(s) => s,
                None => r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            })
        });
    let mut names: Vec<String> = std::env::args().skip(1).collect();
    if names.is_empty() {
        names = vec![
            "PerMov06".into(),
            "PerMov07".into(),
            "HypMov01".into(),
            "TelMov01".into(),
            "credittslrcm".into(),
        ];
    }
    let max_frames: usize = std::env::var("BENCH_MAX_FRAMES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(usize::MAX);

    for name in &names {
        let Some(path) = tsl_movies::find(&game, name) else {
            println!("{name}: not found in {}", game.display());
            continue;
        };
        let t_open = Instant::now();
        let mut s = Stream::open(&path).unwrap();
        let open_ms = t_open.elapsed().as_secs_f64() * 1000.0;
        let has_audio = !s.header.audio.is_empty();
        let fps = s.header.fps();
        let budget_ms = 1000.0 / fps;
        let ahead = fps.ceil() as usize;
        let mut pcm = Vec::new();
        let mut audio_ms_total = 0.0;
        if has_audio {
            s.open_audio(0).unwrap();
            let ta = Instant::now();
            s.decode_audio_until(ahead, &mut pcm).unwrap();
            let _i16 = tsl_movies::audio::to_i16(&pcm);
            audio_ms_total += ta.elapsed().as_secs_f64() * 1000.0;
        }
        let mut rgba = Vec::new();
        let limit = (s.header.frames as usize).min(max_frames);
        let mut vid_ms = Vec::with_capacity(limit);
        let mut yuv_ms = Vec::with_capacity(limit);
        let mut tot_ms = Vec::with_capacity(limit);
        let mut over_budget = 0usize;
        let t_wall = Instant::now();
        for f in 0..limit {
            let tf = Instant::now();
            if has_audio {
                pcm.clear();
                let ta = Instant::now();
                s.decode_audio_until(f + ahead + 1, &mut pcm).unwrap();
                if !pcm.is_empty() {
                    let _i16 = tsl_movies::audio::to_i16(&pcm);
                }
                audio_ms_total += ta.elapsed().as_secs_f64() * 1000.0;
            }
            let tv = Instant::now();
            if !s.next_frame().unwrap() {
                break;
            }
            let vm = tv.elapsed().as_secs_f64() * 1000.0;
            let ty = Instant::now();
            s.rgba(&mut rgba);
            let ym = ty.elapsed().as_secs_f64() * 1000.0;
            let tm = tf.elapsed().as_secs_f64() * 1000.0;
            if tm > budget_ms {
                over_budget += 1;
            }
            vid_ms.push(vm);
            yuv_ms.push(ym);
            tot_ms.push(tm);
        }
        let wall_ms = t_wall.elapsed().as_secs_f64() * 1000.0;
        let n = vid_ms.len().max(1) as f64;
        let vid_avg = vid_ms.iter().sum::<f64>() / n;
        let yuv_avg = yuv_ms.iter().sum::<f64>() / n;
        let aud_avg = audio_ms_total / n;
        let tot_avg = tot_ms.iter().sum::<f64>() / n;
        vid_ms.sort_by(f64::total_cmp);
        yuv_ms.sort_by(f64::total_cmp);
        tot_ms.sort_by(f64::total_cmp);
        println!(
            "{name:14} {}x{} {:4}f @{fps:5.2}fps (budget {budget_ms:5.2}ms) | open={open_ms:4.1}ms | vid avg={vid_avg:5.2} p95={:5.2} max={:5.2}ms | yuv avg={yuv_avg:5.2} max={:5.2}ms | aud avg={aud_avg:4.2}ms | tot avg={tot_avg:5.2} p95={:5.2} max={:5.2}ms (>budget: {over_budget}) | wall={wall_ms:.0}ms",
            s.header.width,
            s.header.height,
            vid_ms.len(),
            pct(&vid_ms, 0.95),
            pct(&vid_ms, 1.0),
            pct(&yuv_ms, 1.0),
            pct(&tot_ms, 0.95),
            pct(&tot_ms, 1.0),
        );
    }
}
