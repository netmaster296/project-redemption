//! tsl-audio: KOTOR II's sound without the game, from the game's own code.
//!
//! - `decode`: the sound files (WAVE, the MP3-behind-WAVE and WAVE-behind-MPEG wrappers, MP3
//! PCM and ADPCM) to PCM.
//! - `files`: where the game finds a sound (samples through the resource manager, streams in
//! StreamSounds, StreamMusic and StreamVoice).
//! - `levels`: priority groups, sliders and the volume, distance and pan formulas.
//! - `rand`: the C runtime's rand and CExoRandInternal.
//! - `system`: CExoSound (sample and stream sources, groups, Render) over a `Backend`.
//! - `pause`: the pause requests, the music duck and the sliders; `occlusion`: OcclusionRender
//! over an `Occluder`.
//! - `object`: CSWCSoundObject (sound objects: lists, intervals, variation, time of day).
//! - `ambient`: CSWCAmbientSound (music, battle music, stingers, the ambience bed).
//! - `attach`, `rumble`: CSWBehaviorAttachSound (a model part's looping 3D sound) and CSWRumblePattern's curves.
//! - `creature`, `combat`: creature sound sets, barks and weapon sounds.
//! - `area`: an area's sound loaded and stepped once a frame; footsteps.
//! - `mixer`: voices mixed to stereo; `MixerBackend` loads sounds as the game finds them.
//! - `output` (feature `playback`): the cpal device.

pub mod ambient;
pub mod battle_clock;
pub mod combat;
pub mod creature;
pub mod area;
pub mod decode;
pub mod engine_tail;
pub mod files;
pub mod jsf_stream;
pub mod levels;
pub mod mixer;
pub mod object;
pub mod occlusion;
#[cfg(feature = "playback")]
pub mod output;
pub mod pause;
pub mod rand;
pub mod setters;
pub mod system;
pub mod voice;

pub use decode::{Codec, Container, Info, Pcm, decode, probe};
