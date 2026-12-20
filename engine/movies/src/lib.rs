pub mod audio;
pub mod bits;
pub mod container;
pub mod huffman;
pub mod stream;
pub mod tables;
pub mod video;
pub mod yuv;

pub use container::{AudioTrack, Error, FrameEntry, Header, Packet};
pub use audio::AudioDecoder;
pub use stream::Stream;
pub use video::{Frame, Plane, VideoDecoder};

/// Where the game finds movie `name`: a file path as given, else NAME.bik in the install's
/// Movies folder (the game's "MOVIES:" alias; CExoMoviePlayerInternal::InitializeMovie
/// resolves a name without an extension as type 0x80f, bik), the name's case ignored.
pub fn find(game: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    let given = std::path::Path::new(name);
    if given.is_file() {
        return Some(given.to_path_buf());
    }
    let stem = name.strip_suffix(".bik").or_else(|| name.strip_suffix(".BIK")).unwrap_or(name);
    let want = format!("{stem}.bik").to_ascii_lowercase();
    let dir = std::fs::read_dir(game).ok()?.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("movies"))?.path();
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_ascii_lowercase() == want))
}

/// The install's movies, by name.
pub fn list(game: &std::path::Path) -> Vec<std::path::PathBuf> {
    let Some(dir) = std::fs::read_dir(game).ok().and_then(|d| d.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("movies"))) else {
        return Vec::new();
    };
    let mut out: Vec<_> = std::fs::read_dir(dir.path()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("bik"))).collect();
    out.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()));
    out
}

/// A movie file read whole, with its video decoder.
pub struct Movie {
    pub header: Header,
    data: Vec<u8>,
    pub video: VideoDecoder,
    /// The next frame to decode.
    next: usize,
}

impl Movie {
    pub fn open(path: &std::path::Path) -> Result<Movie, String> {
        let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Movie::from_bytes(data).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn from_bytes(data: Vec<u8>) -> Result<Movie, Error> {
        let header = Header::parse(&data)?;
        let video = VideoDecoder::new(&header)?;
        Ok(Movie { header, data, video, next: 0 })
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// The frame `next_frame` will decode.
    pub fn position(&self) -> usize {
        self.next
    }

    pub fn packet(&self, i: usize) -> Result<Packet<'_>, Error> {
        self.header.packet(&self.data, i)
    }

    /// Decodes the next frame (false at the end). A frame that fails to decode leaves the
    /// last one up and is reported.
    pub fn next_frame(&mut self) -> Result<bool, Error> {
        if self.next >= self.header.frames as usize {
            return Ok(false);
        }
        let i = self.next;
        self.next += 1;
        let packet = self.header.packet(&self.data, i)?;
        self.video.decode(packet.video)?;
        Ok(true)
    }

    /// Back to the start.
    pub fn rewind(&mut self) {
        self.next = 0;
        self.video.reset();
    }

    pub fn frame(&self) -> &Frame {
        self.video.frame()
    }

    /// The last frame decoded as RGBA rows (binkw32's colours, yuv.rs).
    pub fn rgba(&self, out: &mut Vec<u8>) {
        yuv::to_rgba(self.video.frame(), out);
    }

    /// Every frame's audio of track `track` (0 the first), decoded: interleaved samples (-1..1),
    /// the rate and the channels. A packet that fails keeps the blocks before it.
    pub fn decode_audio(&self, track: usize) -> Result<(Vec<f32>, AudioDecoder), Error> {
        let t = self.header.audio.get(track).ok_or_else(|| Error::Corrupt(format!("no audio track {track}")))?;
        let mut decoder = AudioDecoder::new(t)?;
        let mut out = Vec::new();
        for i in 0..self.header.frames as usize {
            let packet = self.header.packet(&self.data, i)?;
            // A failed packet is counted in the decoder's stats.
            let _ = decoder.decode(packet.audio[track], &mut out);
        }
        Ok((out, decoder))
    }
}
