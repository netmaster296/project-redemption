//! The audio device (cpal's default output), pulling stereo from the mixer on its own thread.

use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::mixer::Mixer;

pub struct Output {
    _stream: cpal::Stream,
    pub rate: u32,
    pub channels: u16,
    pub device: String,
}

/// Opens the default output device at its own rate (the mixer is set to it) and starts it.
pub fn open(mixer: Arc<Mutex<Mixer>>) -> Result<Output, String> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("no audio output device")?;
    let name = device.name().unwrap_or_else(|_| "?".into());
    let supported = device.default_output_config().map_err(|e| format!("audio device {name}: {e}"))?;
    let rate = supported.sample_rate().0;
    let channels = supported.channels();
    if channels == 0 {
        return Err(format!("audio device {name}: reports 0 channels"));
    }
    mixer.lock().unwrap_or_else(|e| e.into_inner()).rate = rate;
    let config: cpal::StreamConfig = supported.config();
    let mut stereo: Vec<f32> = Vec::new();
    let mut fill = move |frames: usize, write: &mut dyn FnMut(usize, usize, f32)| {
        stereo.resize(frames * 2, 0.0);
        match mixer.try_lock() {
            Ok(mut guard) => guard.mix(&mut stereo),
            Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner().mix(&mut stereo),
            Err(std::sync::TryLockError::WouldBlock) => stereo.fill(0.0),
        }
        for f in 0..frames {
            let (l, r) = (stereo[f * 2], stereo[f * 2 + 1]);
            for c in 0..channels as usize {
                let v = match (channels, c) {
                    (1, _) => (l + r) * 0.5,
                    (_, 0) => l,
                    (_, 1) => r,
                    _ => 0.0,
                };
                write(f, c, v);
            }
        }
    };
    let ch = channels as usize;
    let err = move |e: cpal::StreamError| eprintln!("audio: {e}");
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &config,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| fill(data.len() / ch, &mut |f, c, v| data[f * ch + c] = v),
            err,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            &config,
            move |data: &mut [i16], _: &cpal::OutputCallbackInfo| fill(data.len() / ch, &mut |f, c, v| data[f * ch + c] = (v * 32767.0) as i16),
            err,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_output_stream(
            &config,
            move |data: &mut [u16], _: &cpal::OutputCallbackInfo| fill(data.len() / ch, &mut |f, c, v| data[f * ch + c] = ((v * 32767.0) as i32 + 32768) as u16),
            err,
            None,
        ),
        other => return Err(format!("audio device {name}: sample format {other:?} not supported")),
    }
    .map_err(|e| format!("audio device {name}: {e}"))?;
    stream.play().map_err(|e| format!("audio device {name}: {e}"))?;
    Ok(Output { _stream: stream, rate, channels, device: name })
}

#[cfg(test)]
mod tests {
    /// Opens the default device and runs silence through it for a moment (ignored: it needs a
    /// device; `cargo test -p tsl-audio --features playback -- --ignored`).
    #[test]
    #[ignore]
    fn opens_the_default_device() {
        let mixer = std::sync::Arc::new(std::sync::Mutex::new(crate::mixer::Mixer::new(48000)));
        let out = super::open(mixer.clone()).expect("an output device");
        println!("{} at {} Hz, {} channels", out.device, out.rate, out.channels);
        assert_eq!(mixer.lock().unwrap().rate, out.rate);
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}
