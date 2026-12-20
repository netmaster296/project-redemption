//! Writes a movie's first audio track as raw f32le interleaved samples (the layout
//! `ffmpeg -f f32le` writes), and with REF.f32 compares them with another decoder's: the SNR
//! the largest difference and the 16-bit samples that round differently, over the samples both
//! have.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: pcm MOVIE.bik OUT.f32|- [REF.f32]");
        std::process::exit(2);
    }
    let movie = tsl_movies::Movie::open(args[0].as_ref()).unwrap();
    if movie.header.audio.is_empty() {
        println!("{}: no audio", args[0]);
        return;
    }
    let start = std::time::Instant::now();
    let (ours, decoder) = movie.decode_audio(0).unwrap();
    let took = start.elapsed().as_secs_f64();
    if args[1] != "-" {
        let bytes: Vec<u8> = ours.iter().flat_map(|s| s.to_le_bytes()).collect();
        std::fs::write(&args[1], bytes).unwrap();
    }
    print!("{}: {} Hz x {}, {} samples, {:?} in {took:.2} s", args[0], decoder.sample_rate, decoder.channels, ours.len(), decoder.stats);
    if let Some(reference) = args.get(2) {
        let raw = std::fs::read(reference).unwrap();
        let theirs: Vec<f32> = raw.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        let n = ours.len().min(theirs.len());
        let (mut sig, mut err, mut peak, mut differ) = (0f64, 0f64, 0f64, 0usize);
        let q = |s: f32| (s * 32768.0).round().clamp(-32768.0, 32767.0) as i32;
        for i in 0..n {
            let d = (ours[i] - theirs[i]) as f64;
            sig += (theirs[i] as f64).powi(2);
            err += d * d;
            peak = peak.max(d.abs());
            differ += (q(ours[i]) != q(theirs[i])) as usize;
        }
        let snr = if err == 0.0 { f64::INFINITY } else { 10.0 * (sig / err).log10() };
        print!(" | reference {} samples; over {n}: SNR {snr:.1} dB, max diff {peak:.2e}, 16-bit differ {differ}", theirs.len());
    }
    println!();
}
