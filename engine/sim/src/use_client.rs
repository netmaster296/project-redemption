//! What CSWSObject::AIActionUseObject asks of the client when a player opens a container, answered by the
//! viewer that draws the area (tsl-actions' use_object.rs `open`, interact.rs's `UseWorld`).
//!
//! The simulation alone has no client placeable (the 0.5 s, no sound). A viewer fills [`UseClient`] every frame: the
//! lengths of the placeables it draws and the sound player (redemption playsim.rs).

use std::collections::HashMap;
use std::rc::Rc;

use crate::script::Runner;

/// CExoSound::Play3DOneShotSound as the viewer answers it: the sound played at the position, its length in ms.
pub type PlaySound = Rc<dyn Fn(&[u8], [f32; 3]) -> u32>;
/// CExoSound::PlayOneShotSound (2D, group 0x16): action sounds like gui_lockpick / gui_minedisarm / gui_minearm.
pub type PlaySound2d = Rc<dyn Fn(&[u8])>;
/// CSWSCreature::BroadcastVoiceChat(chat) (creature sound set entry).
pub type VoiceChat = Rc<dyn Fn(u32, u8)>;
/// CSWCCreature::GetAnimationLength(id) + animations.2da fireforget flag: `(length_ms, fire_and_forget)`.
pub type AnimInfo = Rc<dyn Fn(u32, u16) -> Option<(f32, i32)>>;

/// The viewer's answers (`Server::use_client`).
#[derive(Clone, Default)]
pub struct UseClient {
    /// GetAnimationLength(0x138) of each placeable the viewer has a client placeable for (by the server's id); None: no
    /// viewer answers, so no placeable has one.
    pub open_lengths: Option<HashMap<u32, f64>>,
    /// The sound player; None: the client plays no sound (CExoSound without its internal object answers 0).
    pub play_sound: Option<PlaySound>,
    /// 2D one-shot player for action sounds (`Call::PlayOneShot`, group 0x16).
    pub play_sound_2d: Option<PlaySound2d>,
    /// Creature SSF voice chat callback (`Call::VoiceChat`).
    pub voice_chat: Option<VoiceChat>,
    /// Creature animation `(length_ms, fire_and_forget)` lookup for `AIActionPlayAnimation`.
    pub anim_info: Option<AnimInfo>,
}

impl std::fmt::Debug for UseClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UseClient")
            .field("open_lengths", &self.open_lengths.as_ref().map(HashMap::len))
            .field("play_sound", &self.play_sound.is_some())
            .field("play_sound_2d", &self.play_sound_2d.is_some())
            .field("voice_chat", &self.voice_chat.is_some())
            .field("anim_info", &self.anim_info.is_some())
            .finish()
    }
}

/// The 2DA resource type.
const TWO_DA: tsl_formats::ResType = tsl_formats::ResType(2017);

fn table(runner: &Runner, name: &str) -> Option<tsl_formats::twoda::TwoDA> {
    let bytes = runner.server.resman.read(name, TWO_DA).ok().flatten()?;
    tsl_formats::twoda::TwoDA::parse(&bytes).ok()
}

/// The use's "Opened" sound for a placeable appearance: Placeables.2da's SoundAppType of the row
/// (GetINTEntry failing leaves the sound empty), then placeableobjsnds.2da's "Opened" of that row (a failed
/// GetCExoStringEntry empties it). Empty when either table is missing.
pub fn opened_sound(runner: &Runner, appearance: u32) -> Vec<u8> {
    let Some(row) = table(runner, "placeables").and_then(|t| t.get(appearance as usize, "soundapptype").and_then(|v| v.trim().parse::<i32>().ok())) else {
        return Vec::new();
    };
    if row < 0 {
        return Vec::new();
    }
    table(runner, "placeableobjsnds").and_then(|t| t.get(row as usize, "opened").map(|s| s.as_bytes().to_vec())).unwrap_or_default()
}

/// GetClientPlaceable's GetAnimationLength(0x138), None without a client placeable.
pub fn animation_length(runner: &Runner, placeable: u32) -> Option<f64> {
    runner.server.use_client.open_lengths.as_ref()?.get(&placeable).copied()
}

/// Play3DOneShotSound's answer: the viewer plays the sound, else 0.
pub fn play_sound(runner: &Runner, sound: &[u8], at: [f32; 3]) -> u32 {
    match runner.server.use_client.play_sound.as_ref() {
        Some(play) if !sound.is_empty() => play(sound, at),
        _ => 0,
    }
}

/// PlayOneShotSound (2D, group 0x16): action sounds (lockpick, mine disarm/arm, door saber).
pub fn play_sound_2d(runner: &Runner, sound: &[u8]) {
    if !sound.is_empty() {
        if let Some(play) = runner.server.use_client.play_sound_2d.as_ref() {
            play(sound);
        } else if let Some(play) = runner.server.use_client.play_sound.as_ref() {
            let _ = play(sound, [0.0; 3]);
        }
    }
}

/// BroadcastVoiceChat(chat) on `creature`.
pub fn voice_chat(runner: &Runner, creature: u32, chat: u8) {
    if let Some(vc) = runner.server.use_client.voice_chat.as_ref() {
        vc(creature, chat);
    }
}

/// Client creature animation `(length_ms, fire_and_forget)` for `AIActionPlayAnimation`.
pub fn client_animation(runner: &Runner, creature: u32, animation: u16) -> Option<(f32, i32)> {
    runner.server.use_client.anim_info.as_ref()?(creature, animation)
}
