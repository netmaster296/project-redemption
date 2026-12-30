//! The sounds the client's code asks for, queued for `--sound` ("Creature sound
//! sets", "Combat sounds" and "Barks"). The combat visuals (combat_fx.rs), which draw the
//! game's rand in the game's order, and the bark display push a [`Call`] where the engine calls
//! PlaySoundSetSound, (the swing and clash events), PlayHitSound, the projectile's
//! sounds and ShowBarkBubble; redemption sound.rs takes them each frame and resolves them over
//! the tables (tsl-audio's creature.rs and combat.rs). The queue only collects once `enable` has
//! been called, so a run without `--sound` keeps nothing.

use std::cell::{Cell, RefCell};

use crate::area::ObjectKind;

/// What the client asked for. Objects are tsl-world ids, as the combat code names them.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    /// CSWCCreature::PlaySoundSetSound(entry, 3D) on `object`; `server`: the server creature's
    /// (dead, current hit points) when known.
    SoundSet { object: u32, entry: u16, server: Option<(bool, i16)> },
    /// An animation event of the swing (SwingShort, SwingLong, SwingTwirl, Clash, HitParry)
    /// on `object`, `digit` being the rand % count the callback drew.
    Swing { object: u32, event: &'static str, digit: u32 },
    /// PlayHitSound(data, 0): the hit on `target` by `attacker`. `parry`: the parry branch
    /// (a parried or deflected result against a parrying target), `digit` the rand % 2.
    Hit(Hit),
    /// A projectile's shot sound (CSWCMessage's ShotSound%d, group 15) or impact sound
    /// (CSWCProjectile's ImpactSound%d, group 14) at a position, the cell of ammunition.2da.
    Bolt { sound: String, at: [f32; 3], group: u8 },
    /// CExoSound::Play3DOneShotSound of a sound the client's code named: at the
    /// position (raised as asked), the priority group, the pitch variance.
    OneShot { sound: String, at: [f32; 3], group: u8, pitch: f32 },
    OneShot2d { sound: String, group: u8, volume: u8 },
    /// ShowBarkBubble's sound: `over` the object (None: OBJECT_INVALID), `at` where the pusher knows it stands (the simulation's
    /// position: a placeable's id in the simulation is not its scene instance's, so the scene's lookup by id can find another).
    Bark { over: Option<u32>, sound: String, at: Option<[f32; 3]> },
    /// Stops any active bark voice stream when the bubble closes, leaves range, or a dialogue opens.
    BarkStop,
    /// A script's call on the area's music or ambience (MusicBackground*, MusicBattle*, AmbientSound*): the server's
    /// CSWSAmbientSound setter (tsl-world's `ServerAmbient`) runs on the server's copy and the 0x28 message it sends is
    /// what the client's area sound applies (tsl-audio's `AmbientSound::apply_message`).
    Area(AreaCall),
    MusicVolume(f32),
    /// A server-to-player frame for the client's sound objects (major 0x17: 2 start, 3 stop, 5 move; the client's
    /// handler, tsl-net's `apply_sound`).
    SoundMessage(Vec<u8>),
    /// on the client's sound object `object`:
    /// its fade and stop over `argument` milliseconds.
    SoundFadeAndStop { object: u32, argument: u32 },
    /// CExoSound's : a pause request (tsl-audio pause.rs).
    Pause { kind: i32, flag: bool },
    Duck(bool),
    /// The minigame's music (CSWMiniGame::Go : CExoStreamingSoundSource::Play(name, 8, 0, 1, 0) on its looping
    /// source), or None: the source deleted with the minigame.
    MinigameMusic(Option<String>),
    /// A dialog's `AmbientTrack` (CGuiInGame::LoadAmbientTrackForDialog : e.g. `mus_sion`
    /// on Harbinger arrival, looping on priority group 4, stopped with a 500 ms fade on CloseDialog).
    DialogAmbient(Option<String>),
    /// Continuous looping movement sound for a rolling/hovering creature (droids, etc.).
    WalkLoop { object: u32, sound: Option<String>, group: u8, at: [f32; 3], pitch_scale: f32 },
    /// Continuous 2D stereo looping sound channel (e.g. swoop bike engines, afterburner boost,
    /// drift repulsors, high-speed wind) with smooth live volume (`0..=127`) and pitch modulation.
    Loop2d { channel: u32, sound: Option<String>, group: u8, volume: u8, pitch_scale: f32 },
    /// Vanilla options screen volume sliders (`0.0..=1.0`).
    MusicSlider(f32),
    VoiceSlider(f32),
    EffectsSlider(f32),
    /// Authoritative simulation `Thing::Sound` `(id, tag, position)` sync for SoundObjectPlay/Stop.
    SyncSoundObjects(Vec<(u32, String, [f32; 3])>),
    /// Live Redeemed overlay audio mixer sliders (`0.0..=1.0` each): master gain, SFX, music, voiceover,
    /// and Force-power VFX attenuation (`force_sfx` scales Force Storm / Wave / Push / Lightning loudness).
    AudioSliders { master: f32, effects: f32, music: f32, voice: f32, force_sfx: f32 },
    /// Custom sample-accurate looping WAV music override (e.g. `bridge_malachor_loop.wav` during the
    /// walkable `154har` Malachor V Command Ship Bridge flashback), or `None` to stop and restore area music.
    CustomMusic(Option<std::path::PathBuf>),
    /// One-shot stereo-panned ambient overheard bridge comms WAV (e.g. `voices/pr_mal_rad_01.wav`),
    /// or `None` to silence immediately when the player enters dialogue or leaves the bridge.
    CustomChatter(Option<(std::path::PathBuf, (f32, f32))>),
    /// Immediately stops all area music, ambience, stingers, custom music/chatter, and UI streams
    /// with zero fade tail (used when full-screen Malachor cinematics start so prior module music
    /// such as `301nar` never leaks under frame 0 or across scene transitions).
    CutsceneSilence,
}

/// Which of the area sound's setters a script called, and with what.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AreaCall {
    Music(bool),
    Battle(bool),
    Ambience(bool),
    /// SetMusicDelay (+4).
    MusicDelay(i32),
    /// SetMusicDayTrack / SetMusicNightTrack: the row and the second argument.
    MusicDay(i32, i32),
    MusicNight(i32, i32),
    /// SetBattleMusicTrack.
    BattleTrack(i32),
    AmbienceDay(i32),
    AmbienceNight(i32),
    AmbienceDayVolume(i32),
    AmbienceNightVolume(i32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub attacker: u32,
    pub target: u32,
    pub target_kind: ObjectKind,
    /// CSWCCombatAttackData.
    pub attack_kind: u8,
    /// The attacker's anim base weapon class.
    pub weapon_class: u8,
    pub parry: bool,
    pub digit: u32,
    /// GetForceShield of the target.
    pub force_shield: bool,
}

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static QUEUE: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
}

/// Starts collecting.
pub fn enable() {
    ON.with(|o| o.set(true));
}

pub fn enabled() -> bool {
    ON.with(Cell::get)
}

pub fn push(call: Call) {
    if enabled() {
        QUEUE.with(|q| q.borrow_mut().push(call));
    }
}

/// Everything asked since the last call.
pub fn take() -> Vec<Call> {
    QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_kept_until_the_sound_is_on() {
        std::thread::spawn(|| {
            push(Call::Bark { over: None, sound: "a".into(), at: None });
            assert!(take().is_empty());
            enable();
            push(Call::Bark { over: Some(3), sound: "b".into(), at: None });
            assert_eq!(take(), vec![Call::Bark { over: Some(3), sound: "b".into(), at: None }]);
            assert!(take().is_empty());
        })
        .join()
        .unwrap();
    }
}

/// What the sound code reads of a creature besides its animations: its SoundSetFile row, its
/// appearance.2da row and the base items in slots 0x10 and 0x20 (hands) and 2 (body).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreatureAudio {
    pub sound_set: i16,
    pub appearance: u16,
    pub right: Option<u32>,
    pub left: Option<u32>,
    pub body: Option<u32>,
}
