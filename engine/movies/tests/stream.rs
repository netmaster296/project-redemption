//! `Stream` (a movie read as it plays) against `Movie` (read whole): the same frames, the same
//! samples, the audio decoded in steps ahead of the video (skipped without the install).
mod common;

use tsl_movies::{Movie, Stream};

#[test]
fn a_stream_decodes_what_a_movie_does() {
    for name in ["ObsidianEnt", "TelMov05", "Legal"] {
        let Some(path) = common::movie(name) else { return };
        let mut whole = Movie::open(&path).unwrap();
        let mut stream = Stream::open(&path).unwrap();
        assert_eq!(whole.header, stream.header, "{name}");
        // The audio in steps of 7 frames, interleaved with the video as playback does.
        let mut samples = Vec::new();
        let tracks = whole.header.audio.len();
        if tracks > 0 {
            stream.open_audio(0).unwrap();
        }
        let (want_audio, _) = if tracks > 0 { whole.decode_audio(0).unwrap() } else { (Vec::new(), tsl_movies::AudioDecoder::with(44100, 2).unwrap()) };
        let mut h_whole = common::FNV_START;
        let mut h_stream = common::FNV_START;
        let mut frames = 0;
        loop {
            let (a, b) = (whole.next_frame().unwrap(), stream.next_frame().unwrap());
            assert_eq!(a, b);
            if !a {
                break;
            }
            for p in [whole.frame().y(), whole.frame().u(), whole.frame().v()] {
                h_whole = common::fnv(p.packed(), h_whole);
            }
            for p in [stream.frame().y(), stream.frame().u(), stream.frame().v()] {
                h_stream = common::fnv(p.packed(), h_stream);
            }
            frames += 1;
            if tracks > 0 && frames % 7 == 0 {
                stream.decode_audio_until(frames + 3, &mut samples).unwrap();
            }
        }
        assert_eq!(h_whole, h_stream, "{name}: video");
        if tracks > 0 {
            stream.decode_audio_until(usize::MAX, &mut samples).unwrap();
            assert_eq!(samples.len(), want_audio.len(), "{name}: audio length");
            assert!(samples == want_audio, "{name}: audio");
        }
        // Rewinding starts both over.
        stream.rewind();
        assert_eq!(stream.position(), 0);
        assert!(stream.next_frame().unwrap());
    }
}
