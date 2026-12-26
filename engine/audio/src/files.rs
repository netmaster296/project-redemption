//! Where the game finds a sound.
//!
//! - A **sample** (CExoSoundSource: one-shot sound objects, footsteps, GUI sounds) is a resource
//! of type WAV (4) through the resource manager (CResHelper<CResWave,4>): override/, the
//! module, then the BIFs (sounds.bif).
//! - A **stream** (CExoStreamingSoundSource: music, area ambience, looping sound objects, voice)
//! is a loose file CExoStreamingSoundSourceInternal::Play names: `HD0:STREAMMUSIC\name`
//! when asked for music, `HD0:STREAMVOICE\...` for voice, else `HD0:STREAMSOUNDS\name`, with the
//! requested type's extension (CExoAliasList::ResolveFileName). Music and ambience ask for MP3
//! (8) first and WAV (4) when that fails; sound objects ask for WAV only.
//! - **Voice** files sit in folders named after the resref: when its first three characters are
//! "gbl", "avo", "000" or a number above 0 (CExoString::AsINT), the file is
//! `STREAMVOICE\<first three>\<the characters from the fourth to three before the end>\<name>`
//! (0013cfd003 -> 001\3cfd\0013cfd003), else `STREAMVOICE\<name>`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_resman::ResMan;

pub const WAV: ResType = ResType(4);
pub const MP3: ResType = ResType(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stream {
    Sounds,
    Music,
    Voice,
}

impl Stream {
    pub fn folder(self) -> &'static str {
        match self {
            Stream::Sounds => "StreamSounds",
            Stream::Music => "StreamMusic",
            Stream::Voice => "StreamVoice",
        }
    }
}

/// CExoString::AsINT: atoi.
fn atoi(s: &str) -> i64 {
    let s = s.trim_start();
    let (sign, digits) = match s.as_bytes().first() {
        Some(b'-') => (-1, &s[1..]),
        Some(b'+') => (1, &s[1..]),
        _ => (1, s),
    };
    let n = digits.bytes().take_while(u8::is_ascii_digit).fold(0i64, |n, d| n.saturating_mul(10).saturating_add((d - b'0') as i64));
    sign * n
}

/// A voice file's path under StreamVoice, without extension, '/'-separated, as Play builds it.
pub fn voice_path(name: &str) -> String {
    let bytes = name.as_bytes();
    if bytes.len() < 3 {
        return name.to_string();
    }
    let prefix = &name[..3];
    let foldered = ["gbl", "avo", "000"].iter().any(|p| prefix.eq_ignore_ascii_case(p)) || atoi(prefix) > 0;
    if !foldered {
        return name.to_string();
    }
    let middle = if bytes.len() >= 6 { &name[3..bytes.len() - 3] } else { "" };
    format!("{prefix}/{middle}/{name}")
}

/// The install's sound folders, indexed case-insensitively (the game runs on Windows), and the
/// resource manager for samples.
pub struct SoundFiles {
    root: PathBuf,
    indexes: HashMap<Stream, HashMap<String, PathBuf>>,
}

impl SoundFiles {
    pub fn new(root: impl Into<PathBuf>) -> SoundFiles {
        SoundFiles { root: root.into(), indexes: HashMap::new() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn index(&mut self, stream: Stream) -> &HashMap<String, PathBuf> {
        let root = self.root.clone();
        self.indexes.entry(stream).or_insert_with(|| {
            let mut index = HashMap::new();
            let mut roots = vec![tsl_formats::install::resolve_path_ci(&root, stream.folder())];
            // Search mounted --redeemed-pack / --resources overlays newest-wins so custom
            // original NPC voices & music in pack/override or pack/StreamVoice play seamlessly
            // without touching the read-only retail game install.
            for overlay in tsl_resman::overlays().into_iter().rev() {
                if stream == Stream::Voice {
                    roots.push(tsl_formats::install::resolve_path_ci(&overlay, "override"));
                }
                roots.push(tsl_formats::install::resolve_path_ci(&overlay, stream.folder()));
            }
            for base in roots {
                let mut stack = vec![(base, String::new())];
                while let Some((dir, prefix)) = stack.pop() {
                    let Ok(listing) = std::fs::read_dir(&dir) else { continue };
                    for e in listing.flatten() {
                        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                        let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
                        match e.file_type() {
                            Ok(t) if t.is_dir() => stack.push((e.path(), rel)),
                            Ok(_) => {
                                index.insert(rel, e.path());
                            }
                            Err(_) => {}
                        }
                    }
                }
            }
            index
        })
    }

    /// The file a stream of `name` and type `restype` opens, if it exists.
    pub fn stream_path(&mut self, stream: Stream, name: &str, restype: ResType) -> Option<PathBuf> {
        let ext = restype.extension()?;
        let stem = match stream {
            Stream::Voice => voice_path(name),
            _ => name.to_string(),
        };
        let key = format!("{stem}.{ext}").to_ascii_lowercase();
        self.index(stream).get(&key).cloned()
    }

    /// What the music and ambience players open: MP3 first, then WAV.
    pub fn music_path(&mut self, name: &str) -> Option<PathBuf> {
        self.stream_path(Stream::Music, name, MP3).or_else(|| self.stream_path(Stream::Music, name, WAV))
    }

    /// Every file of a stream folder (lowercased relative path, path).
    pub fn stream_files(&mut self, stream: Stream) -> Vec<(String, PathBuf)> {
        let mut v: Vec<_> = self.index(stream).iter().map(|(k, p)| (k.clone(), p.clone())).collect();
        v.sort();
        v
    }
}

/// The resource manager as the game sets it up with `module` loaded (chitin.key, the module's
/// .mod or its .rim, _s.rim and _dlg.erf, override/), for the samples and the area's files.
pub fn module_resman(root: &Path, module: &str) -> tsl_formats::Result<ResMan> {
    use tsl_resman::Kind;
    let mut r = ResMan::new(root);
    r.add("HD0:CHITIN", Kind::KeyFile, 0)?;
    let mod_name = format!("MODULES:{module}");
    let has_mod = r
        .file_for(&mod_name, Kind::Encapsulated)
        .is_some_and(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mod")));
    if has_mod {
        r.add(&mod_name, Kind::Encapsulated, 2)?;
    } else {
        r.add(&mod_name, Kind::Image, 0)?;
        let s_name = format!("MODULES:{module}_s");
        if r.file_for(&s_name, Kind::Image).is_some() {
            r.add(&s_name, Kind::Image, 0)?;
        }
        let dlg_name = format!("MODULES:{module}_dlg");
        if r.file_for(&dlg_name, Kind::Encapsulated)
            .is_some_and(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("erf")))
        {
            r.add(&dlg_name, Kind::Encapsulated, 2)?;
        }
    }
    r.add("OVERRIDE:", Kind::Directory, 0)?;
    Ok(r)
}

/// A sample's bytes through the resource manager (type WAV).
pub fn sample(resman: &ResMan, name: &str) -> Option<Vec<u8>> {
    resman.read(name, WAV).ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_folders() {
        assert_eq!(voice_path("0013cfd003"), "001/3cfd/0013cfd003");
        assert_eq!(voice_path("gblbaodur354"), "gbl/baodur/gblbaodur354");
        assert_eq!(voice_path("502merch001"), "502/merch/502merch001");
        assert_eq!(voice_path("000xyz001"), "000/xyz/000xyz001");
        // Not a number above 0, nor one of the three: straight under StreamVoice.
        assert_eq!(voice_path("n_darth001"), "n_darth001");
        assert_eq!(voice_path("0x"), "0x");
    }

    #[test]
    fn atoi_like_the_crt() {
        assert_eq!((atoi("001"), atoi("12a"), atoi("abc"), atoi(" -3"), atoi("000")), (1, 12, 0, -3, 0));
    }

    #[test]
    fn overlay_override_voice_streams_resolve_for_custom_npcs() {
        let tmp = std::env::temp_dir().join(format!("pr_audio_overlay_test_{}", std::process::id()));
        let ovr = tmp.join("override");
        std::fs::create_dir_all(&ovr).unwrap();
        let wav = ovr.join("pr_test_voice.wav");
        std::fs::write(&wav, b"RIFF\x24\x00\x00\x00WAVEfmt ").unwrap();
        tsl_resman::add_overlay(&tmp);
        let mut files = SoundFiles::new(tmp.join("empty_game"));
        let found = files.stream_path(Stream::Voice, "pr_test_voice", WAV);
        assert_eq!(found.as_deref(), Some(wav.as_path()));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
