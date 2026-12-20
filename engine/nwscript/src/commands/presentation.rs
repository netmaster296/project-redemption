//! What a handler asks of the client or the server is a [`Request`], in the order the engine
//! calls, with the values it passes; what it asks of the world before deciding is a [`Presentation`]
//! query. tsl-sim's `presentation.rs` implements the trait over its server and queues the
//! requests for the viewer; the runtime would call the client functions each request names.

use crate::vm::Value;

use super::INVALID;

/// 0xfffff82f: the code most handlers end with when a pop fails.
pub const POP_FAILED: i32 = -2001;
/// 0xfffff830: a failed push, and the pop code of a few handlers (ActionStartConversation,
/// SpeakOneLinerConversation, SetMusicVolume, SetCustomToken).
pub const PUSH_FAILED: i32 = -2000;

/// The VM stack as a handler pops it (CVirtualMachine::StackPop*, the string
/// the vector, an engine structure of a type).
pub trait Stack {
    fn int(&mut self) -> Option<i32>;
    fn float(&mut self) -> Option<f32>;
    fn object(&mut self) -> Option<u32>;
    fn string(&mut self) -> Option<String>;
    fn vector(&mut self) -> Option<[f32; 3]>;
    /// An engine structure of this type (2: a location); its handle.
    fn engine(&mut self, kind: u8) -> Option<u32>;
}

/// Arguments already popped by a host, first parameter first (each pop takes the next one).
pub struct Args<'a> {
    values: &'a [Value],
    at: usize,
}

impl<'a> Args<'a> {
    pub fn new(values: &'a [Value]) -> Self {
        Args { values, at: 0 }
    }

    /// How many arguments the handler has not popped.
    pub fn left(&self) -> usize {
        self.values.len() - self.at
    }

    fn next(&mut self) -> Option<&'a Value> {
        let v = self.values.get(self.at)?;
        self.at += 1;
        Some(v)
    }
}

impl Stack for Args<'_> {
    fn int(&mut self) -> Option<i32> {
        match self.next()? {
            Value::Int(v) => Some(*v),
            _ => None,
        }
    }
    fn float(&mut self) -> Option<f32> {
        match self.next()? {
            Value::Float(v) => Some(*v),
            _ => None,
        }
    }
    fn object(&mut self) -> Option<u32> {
        match self.next()? {
            Value::Object(v) => Some(*v),
            _ => None,
        }
    }
    fn string(&mut self) -> Option<String> {
        match self.next()? {
            Value::String(v) => Some(v.clone()),
            _ => None,
        }
    }
    fn vector(&mut self) -> Option<[f32; 3]> {
        let (x, y, z) = (self.float()?, self.float()?, self.float()?);
        Some([x, y, z])
    }
    fn engine(&mut self, kind: u8) -> Option<u32> {
        match self.next()? {
            Value::Engine(k, h) if *k == kind => Some(*h),
            _ => None,
        }
    }
}

/// An area's ambient sound object, the calls AmbientSound* make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmbientOp {
    /// dispatch table (1) and (0): AmbientSoundPlay and AmbientSoundStop.
    Playing(bool),
    /// dispatch table : the day track (a row of the ambient sound table).
    ChangeDay(i32),
    /// dispatch table : the night track.
    ChangeNight(i32),
    /// : the day volume (0 to 100, else ignored there).
    DayVolume(i32),
    /// : the night volume.
    NightVolume(i32),
}

/// An area's music object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicOp {
    /// dispatch table +0: MusicBackgroundPlay (true) and Stop (false).
    BackgroundPlaying(bool),
    /// dispatch table +4: MusicBackgroundSetDelay(delay).
    BackgroundDelay(i32),
    /// dispatch table +8: MusicBackgroundChangeDay(track, extra).
    BackgroundDay(i32, i32),
    /// dispatch table : MusicBackgroundChangeNight(track, extra).
    BackgroundNight(i32, i32),
    /// dispatch table : MusicBattlePlay (true) and Stop (false).
    BattlePlaying(bool),
    /// dispatch table : MusicBattleChange(track).
    BattleChange(i32),
}

/// What a handler asks for, with the values it passes, in the order the engine makes the calls.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// An area's ambient sound (`area` is the object the script named).
    Ambient { area: u32, op: AmbientOp },
    /// An area's music.
    Music { area: u32, op: MusicOp },
    /// SetMusicVolume: on the sound engine, the volume clamped to 0..1.
    MusicVolume { volume: f32 },
    /// PlaySound: action 0x17 (group 0xffff) added to the caller with the sound's name.
    PlaySoundAction { caller: u32, sound: String },
    /// SoundObjectSetPosition: on the sound object.
    SoundObjectPosition { object: u32, position: [f32; 3] },
    /// SoundObjectFadeAndStop:.
    SoundObjectFadeAndStop { object: u32, milliseconds: i32 },
    /// CExoInput::ClearEvents (PlayMovie, between its two pops).
    ClearInputEvents,
    /// CClientExoApp::ResetDriveAcceleration (PlayMovie).
    ResetDriveAcceleration,
    /// The sound engine's : PlayMovie pauses the music (mode 3, when it is not
    /// streaming it) and afterwards sets mode 0.
    SoundEngineMode { mode: i32 },
    /// CClientExoAppInternal::HideLoadScreen(0, 1, 1) (PlayMovie).
    HideLoadScreen,
    /// : the movie, played now.
    PlayMovie { name: String, streaming_music: bool },
    QueueMovie { name: String, flag: i32 },
    PlayMovieQueue { allow_skips: i32 },
    /// PlayVisualAreaEffect: the player's creature's area plays visual effect `effect` at the
    /// location (a handle; the handler frees it).
    VisualAreaEffect { effect: u16, location: u32 },
    /// PlayOverlayAnimation: the creature's client creature plays animation 0x290d (overlay 0x7b).
    OverlayAnimation { creature: u32, animation: u16 },
    /// CSWSPlayer::SetAreaTransitionBMP(id, bmp) for the caller's player.
    AreaTransitionBmp { caller: u32, id: i32, bmp: String },
    MapPinEnabled { waypoint: u32, enabled: i32 },
    /// RevealMap(point, -1): on the module's area map (everything explored).
    RevealWholeMap,
    /// RevealMap(point, radius): CSWSAreaMap::SetWorldPointExplored(x, y, z, radius).
    RevealMapPoint { point: [f32; 3], radius: i32 },
    /// SetAreaFogColor: the server area's is the packed color (red low byte, 8 bits each
    /// truncated from 0..1 * 255), then the client area (looked up on demand) takes the floats
    AreaFogColor { area: u32, rgb: [f32; 3], packed: u32 },
    /// EnableRendering: the object's flag changed to `hidden`, and its client object's model
    /// parts (0xff, 0xfe, and for a creature the right hand, left hand and armor slots 0x10, 0x20, 1)
    /// shown or hidden.
    Rendering { object: u32, hidden: bool },
    VideoEffect { effect: i32 },
    /// DisableVideoEffect: set to 0 and CClientExoApp::DisableVideoEffect.
    VideoEffectOff,
    Rain { intensity: f32 },
    SpeedBlur { on: bool, amount: Option<f32> },
    /// PauseGame: CClientExoApp::SetPausedByCombat(paused, 0, 0).
    Paused { paused: i32 },
    /// EndGame: (seconds 60.0 for a nonzero flag, else 0).
    EndGame { flag: i32, seconds: f32 },
    /// StartCreditSequence: the in-game GUI's credit call with the color (-1,-1,-1 for a nonzero
    /// flag, else 0,0,0) and the string popped after the flag.
    CreditSequence { color: [f32; 3], text: String },
    /// ShowTutorialWindow:.
    TutorialWindow { number: i32 },
    /// DisplayMessageBox: the in-game GUI's message box shown for the string reference, with
    /// the icon name; no cancel, no callback, set, the game paused (SetPausedByCombat(1, 0xc
    /// 0)) and the panel added.
    MessageBox { strref: i32, icon: String },
    /// DisplayDatapad: the datapad panel with the object's text: the object is read as an item
    /// (CSWSItem, DescIdentified, CExoLocString::GetString(0, 0); the field keeps its old name
    /// `placeable`), its local boolean 94 set; the game paused like the message box.
    Datapad { placeable: u32 },
    /// ShowDemoScreen:.
    DemoScreen { name: String, ints: [i32; 4] },
    /// PopUpGUIPanel / PopUpDeathGUIPanel: CSWSMessage::SendServerToPlayerPopUpGUIPanel(player,
    /// panel, respawn, wait, help strref, help text).
    PopUpPanel { player: u32, panel: i32, respawn: bool, wait: bool, help_strref: i32, help_text: String },
    /// ShowUpgradeScreen: (the override 2DA
    /// is popped for an argument count over 4 and set on the screen).
    UpgradeScreen { item: u32, character: u32, no_creation: i32, no_upgrade: i32, background: String },
    /// ShowChemicalUpgradeScreen:.
    ChemicalScreen { character: u32 },
    /// ShowSwoopUpgradeScreen:.
    SwoopUpgradeScreen,
    /// ShowLevelUpGUI: the level up panel opened.
    LevelUpGui,
    /// ShowGalaxyMap:.
    GalaxyMap { planet: i32 },
    /// ResetDialogState (and a BeginConversation that did not start): CGuiInGame::SetGlobalDialogState.
    GlobalDialogState { state: i32 },
    /// SetLockOrientationInDialog:.
    LockOrientationInDialog { object: u32, lock: i32 },
    /// SetLockHeadFollowInDialog:.
    LockHeadFollowInDialog { object: u32, lock: i32 },
    /// SetCustomToken(n > 9): CTlkTable::SetCustomToken, then to every player.
    CustomToken { number: i32, text: String },
    /// SpeakOneLinerConversation: the caller says the DLG's one-liner.
    OneLiner { caller: u32, resref: String, target: u32 },
    /// OpenStore: the store's and set (markup, markdown), the store GUI opened
    /// and a CScriptEvent (type 0x16) posted to the player's creature, due now.
    OpenStore { store: u32, player: u32, markup: i32, markdown: i32 },
    StartNewModule { module: String, waypoint: String, movies: [String; 6] },
    /// CGuiInGame::StartGlobalFade(0, 0, 0, black): StartNewModule's, when a conversation or fade
    /// is showing.
    StartGlobalFade,
    /// YavinHackDoorClose: CSWSDoor::SetOpenState(0, 0).
    DoorClosed { door: u32 },
}

/// The game's answers a handler decides by.
pub trait Presentation {
    /// The script's OBJECT_SELF: +8 of the commands object when +4 is 1.
    fn caller(&mut self) -> Option<u32>;
    /// +8 of the commands object whether +4 says so or not (SetAreaTransitionBMP reads it so).
    fn caller_raw(&mut self) -> u32;
    /// CServerExoApp::GetAreaByGameObjectID(object) != 0.
    fn area_exists(&mut self, object: u32) -> bool;
    /// The object is a game object, AsSWSObject is not null and its (takes
    /// commands) is not 0.
    fn takes_commands(&mut self, object: u32) -> bool;
    /// != 0: the id is a sound object (type 0x10) and its dispatch table says so.
    fn sound_object(&mut self, object: u32) -> bool;
    /// The talk table entry's sound length (CTlkTable::Fetch's third field), None when the entry
    /// is not found.
    fn strref_sound_length(&mut self, strref: i32) -> Option<f32>;
    /// CClientExoApp::IsMoviePlaying.
    fn movie_playing(&mut self) -> i32;
    fn rumble(&mut self, start: bool, pattern: i32) -> i32;
    /// The player's creature (CServerExoApp::GetPlayerCreatureId) is a creature that has an area.
    fn player_area(&mut self) -> bool;
    /// CServerExoApp::GetClientObjectByObjectId(id) != 0 (the id is a player's creature).
    fn client_object(&mut self, object: u32) -> bool;
    /// GetWaypointByGameObjectID(object) has a map note.
    fn waypoint_with_note(&mut self, object: u32) -> bool;
    /// CServerExoApp::GetModule is not null and its (the area map) is not 0.
    fn module_map(&mut self) -> bool;
    /// The object as EnableRendering reads it: None when it is no game object or AsSWSObject is null
    /// else its (rendering hidden).
    fn rendering_hidden(&mut self, object: u32) -> Option<bool>;
    /// PlayOverlayAnimation's checks: the object is a game object of type 5, AsSWSCreature is not
    /// null; Some(has a client creature).
    fn creature_with_client(&mut self, object: u32) -> Option<bool>;
    /// The client module's weather object (CClientExoApp::GetModule ) is not null.
    fn client_weather(&mut self) -> bool;
    fn message_panel(&mut self, datapad: bool) -> bool;
    /// is not null.
    fn game_object(&mut self, object: u32) -> bool;
    /// : ShowLevelUpGUI's answer.
    fn level_up_gui(&mut self) -> i32;
    /// "LIVE<n>" has a path in the alias list (CExoAliasList::GetAliasPath).
    fn live_alias(&mut self, n: i32) -> bool;
    /// CServerExoApp's last conversation name.
    fn last_conversation(&mut self) -> String;
    /// A door with this id exists (GetDoorByGameObjectID).
    fn door(&mut self, object: u32) -> bool;
    /// The store.
    fn store(&mut self, object: u32) -> bool;
    /// SpeakOneLinerConversation's caller is a game object with AsSWSObject not null.
    fn speaker(&mut self, object: u32) -> bool;
    fn gui_busy(&mut self) -> bool;
    /// What the handler asks for.
    fn request(&mut self, request: Request);
}

/// What a handler leaves: 0 or its error code, and what it pushed.
#[derive(Clone, Debug, PartialEq)]
pub struct Done {
    pub code: i32,
    pub push: Option<Value>,
}

impl Done {
    fn ok() -> Done {
        Done { code: 0, push: None }
    }
    fn err(code: i32) -> Done {
        Done { code, push: None }
    }
    fn int(v: i32) -> Done {
        Done { code: 0, push: Some(Value::Int(v)) }
    }
}

/// One handler: where it is, its size, the routines it answers and the number of pop and push
/// failure codes the engine has in it (2001 / 2000).
pub struct Handler {
    pub address: u32,
    pub size: u32,
    pub routines: &'static [u16],
    pub pop_codes: u32,
    pub push_codes: u32,
    pub name: &'static str,
}

macro_rules! handlers {
    ($(($a:literal, $s:literal, [$($r:literal),*], $p:literal, $q:literal, $n:literal)),* $(,)?) => {
        pub const HANDLERS: &[Handler] = &[$(Handler { address: $a, size: $s, routines: &[$($r),*], pop_codes: $p, push_codes: $q, name: $n }),*];
    };
}

// (address, size, routines, 0xfffff82f immediates, 0xfffff830 immediates, what)
handlers! {
    (0x0066ad10, 2343, [204], 3, 7, "ActionStartConversation"),
    (0x0066df70, 2159, [255], 2, 1, "BeginConversation"),
    (0x0068ba10, 144, [711], 0, 1, "GetLastConversation"),
    (0x00693710, 325, [417], 0, 2, "SpeakOneLinerConversation"),
    (0x006910e0, 401, [284], 0, 2, "SetCustomToken"),
    (0x00699380, 45, [749], 0, 0, "ResetDialogState"),
    (0x00698070, 140, [505], 2, 0, "SetLockOrientationInDialog"),
    (0x00698100, 140, [506], 2, 0, "SetLockHeadFollowInDialog"),
    (0x0066d2b0, 369, [433, 434, 435, 436, 567, 568], 2, 0, "AmbientSound*"),
    (0x0068d160, 392, [425, 426, 427, 428, 429], 3, 0, "MusicBackground*"),
    (0x0068d300, 265, [430, 431, 432], 2, 0, "MusicBattle*"),
    (0x00699800, 156, [765], 0, 1, "SetMusicVolume"),
    (0x0068ea70, 380, [46], 1, 0, "PlaySound"),
    (0x00693400, 147, [416], 2, 0, "SoundObjectSetPosition"),
    (0x00693580, 152, [745], 2, 0, "SoundObjectFadeAndStop"),
    (0x006892a0, 262, [571], 1, 1, "GetStrRefSoundDuration"),
    (0x0068e720, 346, [733], 2, 0, "PlayMovie"),
    (0x0069a3f0, 217, [806], 2, 0, "QueueMovie"),
    (0x0069a4d0, 67, [807], 1, 0, "PlayMovieQueue"),
    (0x0069a3a0, 65, [805], 0, 1, "IsMoviePlaying"),
    (0x0068ea10, 96, [370], 1, 1, "PlayRumblePattern"),
    (0x00694170, 96, [371], 1, 1, "StopRumblePattern"),
    (0x0068ebf0, 225, [677], 2, 0, "PlayVisualAreaEffect"),
    (0x0068f440, 273, [854], 2, 0, "PlayOverlayAnimation"),
    (0x00690c00, 241, [203], 2, 0, "SetAreaTransitionBMP"),
    (0x00692490, 314, [386], 2, 0, "SetMapPinEnabled"),
    (0x006987a0, 208, [515], 2, 0, "RevealMap"),
    (0x00699000, 216, [746], 4, 0, "SetAreaFogColor"),
    (0x00698190, 1350, [871], 2, 0, "EnableRendering"),
    (0x006986e0, 103, [508], 1, 0, "EnableVideoEffect"),
    (0x00698750, 71, [510], 0, 0, "DisableVideoEffect"),
    (0x0069bde0, 179, [863], 1, 0, "EnableRain"),
    (0x00692890, 117, [563], 2, 0, "SWMG_SetSpeedBlurEffect"),
    (0x00697120, 71, [57], 1, 0, "PauseGame"),
    (0x00678690, 111, [564], 1, 0, "EndGame"),
    (0x00698980, 314, [518], 2, 0, "StartCreditSequence"),
    (0x006988e0, 80, [517], 1, 0, "ShowTutorialWindow"),
    (0x0069bea0, 372, [864], 2, 0, "DisplayMessageBox"),
    (0x0069c020, 467, [865], 1, 0, "DisplayDatapad"),
    (0x0069aec0, 416, [821], 5, 0, "ShowDemoScreen"),
    (0x0068ece0, 521, [388, 554], 6, 0, "PopUpGUIPanel"),
    (0x00692c80, 81, [265], 0, 1, "ShowLevelUpGUI"),
    (0x00692e50, 455, [354], 5, 0, "ShowUpgradeScreen"),
    (0x00699df0, 81, [773], 1, 0, "ShowChemicalUpgradeScreen"),
    (0x00699e50, 48, [785], 0, 0, "ShowSwoopUpgradeScreen"),
    (0x00697460, 74, [739], 1, 0, "ShowGalaxyMap"),
    (0x0068d7d0, 690, [378], 2, 0, "OpenStore"),
    (0x00693c10, 1372, [509], 8, 0, "StartNewModule"),
    (0x00699240, 305, [748], 1, 1, "GetIsLiveContentAvailable"),
    (0x0069a520, 88, [808], 1, 0, "YavinHackDoorClose"),
}

/// The handler for a routine, by the registry's table.
pub fn handler_of(routine: u16) -> Option<&'static Handler> {
    HANDLERS.iter().find(|h| h.routines.contains(&routine))
}

fn pop<T>(v: Option<T>, code: i32) -> Result<T, Done> {
    v.ok_or(Done::err(code))
}

/// Run the handler of `routine` (argument count `argc`): None for a routine this module does not
/// hold (ActionStartConversation and BeginConversation are in `conversation`, over their own
/// environments).
pub fn run(routine: u16, argc: i32, stack: &mut dyn Stack, env: &mut dyn Presentation) -> Option<Done> {
    let result = match routine {
        711 => get_last_conversation(env),
        417 => speak_one_liner(argc, stack, env),
        284 => set_custom_token(stack, env),
        749 => reset_dialog_state(env),
        505 => lock_in_dialog(false, stack, env),
        506 => lock_in_dialog(true, stack, env),
        433..=436 | 567 | 568 => ambient_sound(routine, argc, stack, env),
        425..=429 => music_background(routine, argc, stack, env),
        430..=432 => music_battle(routine, argc, stack, env),
        765 => set_music_volume(stack, env),
        46 => play_sound(stack, env),
        416 => sound_object_set_position(stack, env),
        745 => sound_object_fade_and_stop(stack, env),
        571 => get_strref_sound_duration(stack, env),
        733 => play_movie(stack, env),
        806 => queue_movie(stack, env),
        807 => play_movie_queue(stack, env),
        805 => Ok(Done::int(env.movie_playing())),
        370 | 371 => rumble(routine == 370, stack, env),
        677 => play_visual_area_effect(stack, env),
        854 => play_overlay_animation(stack, env),
        203 => set_area_transition_bmp(stack, env),
        386 => set_map_pin_enabled(stack, env),
        515 => reveal_map(stack, env),
        746 => set_area_fog_color(stack, env),
        871 => enable_rendering(stack, env),
        508 => enable_video_effect(stack, env),
        510 => {
            env.request(Request::VideoEffectOff);
            Ok(Done::ok())
        }
        863 => enable_rain(stack, env),
        563 => speed_blur(argc, stack, env),
        57 => pause_game(stack, env),
        564 => end_game(argc, stack, env),
        518 => start_credit_sequence(stack, env),
        517 => show_tutorial_window(stack, env),
        864 => display_message_box(argc, stack, env),
        865 => display_datapad(stack, env),
        821 => show_demo_screen(stack, env),
        388 | 554 => pop_up_gui_panel(routine, stack, env),
        265 => Ok(Done::int(env.level_up_gui())),
        354 => show_upgrade_screen(argc, stack, env),
        773 => show_chemical_upgrade_screen(stack, env),
        785 => {
            env.request(Request::SwoopUpgradeScreen);
            Ok(Done::ok())
        }
        739 => show_galaxy_map(stack, env),
        378 => open_store(argc, stack, env),
        509 => start_new_module(argc, stack, env),
        748 => get_is_live_content_available(stack, env),
        808 => yavin_hack_door_close(stack, env),
        _ => return None,
    };
    Some(result.unwrap_or_else(|d| d))
}

type R = Result<Done, Done>;

// --- conversations' client side ----------------------------------------------------------------

/// GetLastConversation: pushes the server's last conversation name.
fn get_last_conversation(env: &mut dyn Presentation) -> R {
    Ok(Done { code: 0, push: Some(Value::String(env.last_conversation())) })
}

/// SpeakOneLinerConversation: the resref when there is an argument ("" else), the
/// target when there are two (OBJECT_INVALID else); a failed pop ends with -2000. A caller that is
/// an object with AsSWSObject makes the one-liner.
fn speak_one_liner(argc: i32, stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let mut resref = String::new();
    let mut target = INVALID;
    if argc > 0 {
        resref = pop(stack.string(), PUSH_FAILED)?;
    }
    if argc > 1 {
        target = pop(stack.object(), PUSH_FAILED)?;
    }
    if let Some(caller) = env.caller()
        && env.speaker(caller)
    {
        env.request(Request::OneLiner { caller, resref, target });
    }
    Ok(Done::ok())
}

/// SetCustomToken: the token number, then its text (a failed pop ends with -2000); only numbers over 9 are set (the
/// talk table's, and every player's client is told).
fn set_custom_token(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let number = pop(stack.int(), PUSH_FAILED)?;
    let text = pop(stack.string(), PUSH_FAILED)?;
    if number > 9 {
        env.request(Request::CustomToken { number, text });
    }
    Ok(Done::ok())
}

/// ResetDialogState: SetGlobalDialogState(0).
fn reset_dialog_state(env: &mut dyn Presentation) -> R {
    env.request(Request::GlobalDialogState { state: 0 });
    Ok(Done::ok())
}

/// SetLockOrientationInDialog and SetLockHeadFollowInDialog: the object
/// then the flag; for an object other than OBJECT_INVALID the in-game GUI gets the client id and
/// the flag.
fn lock_in_dialog(head: bool, stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let object = pop(stack.object(), POP_FAILED)?;
    let lock = pop(stack.int(), POP_FAILED)?;
    if object != INVALID {
        env.request(if head { Request::LockHeadFollowInDialog { object, lock } } else { Request::LockOrientationInDialog { object, lock } });
    }
    Ok(Done::ok())
}

// --- sound and music ---------------------------------------------------------------------------

/// The AmbientSound* handler: the area object; with an argument count over 1 an integer
/// (0 else). Routine 433 plays, 434 stops, 435/436 change the day/night track, 567/568 set the
/// volumes, on the area the object is in (nothing when there is none).
fn ambient_sound(routine: u16, argc: i32, stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let area = pop(stack.object(), POP_FAILED)?;
    let value = if argc > 1 { pop(stack.int(), POP_FAILED)? } else { 0 };
    if env.area_exists(area) {
        let op = match routine {
            433 => AmbientOp::Playing(true),
            434 => AmbientOp::Playing(false),
            435 => AmbientOp::ChangeDay(value),
            436 => AmbientOp::ChangeNight(value),
            567 => AmbientOp::DayVolume(value),
            _ => AmbientOp::NightVolume(value),
        };
        env.request(Request::Ambient { area, op });
    }
    Ok(Done::ok())
}

/// The MusicBackground* handler: the object; two integers more for an argument count
/// over 1 and over 2 (0 else).
fn music_background(routine: u16, argc: i32, stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let area = pop(stack.object(), POP_FAILED)?;
    let a = if argc > 1 { pop(stack.int(), POP_FAILED)? } else { 0 };
    let b = if argc > 2 { pop(stack.int(), POP_FAILED)? } else { 0 };
    if env.area_exists(area) {
        let op = match routine {
            425 => MusicOp::BackgroundPlaying(true),
            426 => MusicOp::BackgroundPlaying(false),
            427 => MusicOp::BackgroundDelay(a),
            428 => MusicOp::BackgroundDay(a, b),
            _ => MusicOp::BackgroundNight(a, b),
        };
        env.request(Request::Music { area, op });
    }
    Ok(Done::ok())
}

/// The MusicBattle* handler.
fn music_battle(routine: u16, argc: i32, stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let area = pop(stack.object(), POP_FAILED)?;
    let a = if argc > 1 { pop(stack.int(), POP_FAILED)? } else { 0 };
    if env.area_exists(area) {
        let op = match routine {
            430 => MusicOp::BattlePlaying(true),
            431 => MusicOp::BattlePlaying(false),
            _ => MusicOp::BattleChange(a),
        };
        env.request(Request::Music { area, op });
    }
    Ok(Done::ok())
}

fn set_music_volume(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let v = pop(stack.float(), PUSH_FAILED)?;
    let low = if v < 0.0 { 0.0 } else { v };
    let volume = if low >= 1.0 || low.is_nan() { 1.0 } else if v < 0.0 { 0.0 } else { v };
    env.request(Request::MusicVolume { volume });
    Ok(Done::ok())
}

/// PlaySound: the sound's name; a caller that is an object taking commands gets action
/// 0x17 with it.
fn play_sound(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let sound = pop(stack.string(), POP_FAILED)?;
    if let Some(caller) = env.caller()
        && env.takes_commands(caller)
    {
        env.request(Request::PlaySoundAction { caller, sound });
    }
    Ok(Done::ok())
}

/// SoundObjectSetPosition: the sound object and a vector.
fn sound_object_set_position(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let object = pop(stack.object(), POP_FAILED)?;
    let position = pop(stack.vector(), POP_FAILED)?;
    if env.sound_object(object) {
        env.request(Request::SoundObjectPosition { object, position });
    }
    Ok(Done::ok())
}

/// fistp with the control word set to truncate (`or 0xc00`): the integer indefinite, 0x8000...
/// for NaN and what does not fit, whose low dword is what the handlers keep.
fn truncate64_low(x: f64) -> i32 {
    // 2^63: what an i64 holds ends here.
    const LIMIT: f64 = 9_223_372_036_854_775_808.0;
    if x.is_nan() || x >= LIMIT || x < -LIMIT {
        0
    } else {
        x.trunc() as i64 as i32
    }
}

/// SoundObjectFadeAndStop: the sound object, the seconds; the milliseconds are the
/// float times 1000.0 (a double) truncated to 64 bits, the low dword kept.
fn sound_object_fade_and_stop(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let object = pop(stack.object(), POP_FAILED)?;
    let seconds = pop(stack.float(), POP_FAILED)?;
    let milliseconds = truncate64_low(f64::from(seconds) * 1000.0);
    if env.sound_object(object) {
        env.request(Request::SoundObjectFadeAndStop { object, milliseconds });
    }
    Ok(Done::ok())
}

/// GetStrRefSoundDuration: the talk table entry's sound length as a float, 0.0 for a
/// negative reference or an entry not found.
fn get_strref_sound_duration(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let strref = pop(stack.int(), POP_FAILED)?;
    let length = if strref < 0 { None } else { env.strref_sound_length(strref) };
    Ok(Done { code: 0, push: Some(Value::Float(length.unwrap_or(0.0))) })
}

// --- movies ------------------------------------------------------------------------------------

/// PlayMovie: the name; the input events cleared and the drive acceleration reset (even
/// when the next pop fails); the music flag; the sound engine paused (mode 3) when it is 0; the load
/// screen hidden; the movie; the sound engine back to mode 0.
fn play_movie(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let name = pop(stack.string(), POP_FAILED)?;
    env.request(Request::ClearInputEvents);
    env.request(Request::ResetDriveAcceleration);
    let streaming = pop(stack.int(), POP_FAILED)?;
    if streaming == 0 {
        env.request(Request::SoundEngineMode { mode: 3 });
    }
    env.request(Request::HideLoadScreen);
    env.request(Request::PlayMovie { name, streaming_music: streaming != 0 });
    env.request(Request::SoundEngineMode { mode: 0 });
    Ok(Done::ok())
}

/// QueueMovie: the name, the flag.
fn queue_movie(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let name = pop(stack.string(), POP_FAILED)?;
    let flag = pop(stack.int(), POP_FAILED)?;
    env.request(Request::QueueMovie { name, flag });
    Ok(Done::ok())
}

/// PlayMovieQueue.
fn play_movie_queue(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let allow_skips = pop(stack.int(), POP_FAILED)?;
    env.request(Request::PlayMovieQueue { allow_skips });
    Ok(Done::ok())
}

fn rumble(start: bool, stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let pattern = pop(stack.int(), POP_FAILED)?;
    Ok(Done::int(env.rumble(start, pattern)))
}

// --- the world ---------------------------------------------------------------------------------

/// PlayVisualAreaEffect: the effect number (its low 16 bits), then a location; the
/// player's creature's area plays it, and the location is freed in any case once there is a
/// creature.
fn play_visual_area_effect(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let effect = pop(stack.int(), POP_FAILED)?;
    let location = pop(stack.engine(2), POP_FAILED)?;
    if env.player_area() {
        env.request(Request::VisualAreaEffect { effect: effect as u16, location });
    }
    Ok(Done::ok())
}

/// The overlay animation 0x7b is the only one with a client animation (0x290d).
pub const OVERLAY_ANIMATION: i32 = 0x7b;
pub const OVERLAY_ANIMATION_ID: u16 = 0x290d;

/// PlayOverlayAnimation: the creature, the overlay number.
fn play_overlay_animation(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let creature = pop(stack.object(), POP_FAILED)?;
    let overlay = pop(stack.int(), POP_FAILED)?;
    if env.creature_with_client(creature) == Some(true) && overlay == OVERLAY_ANIMATION {
        env.request(Request::OverlayAnimation { creature, animation: OVERLAY_ANIMATION_ID });
    }
    Ok(Done::ok())
}

/// SetAreaTransitionBMP: the number, then the picture; the caller's player (its
/// object +8, +4 not looked at) takes it.
fn set_area_transition_bmp(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let id = pop(stack.int(), POP_FAILED)?;
    let bmp = pop(stack.string(), POP_FAILED)?;
    let caller = env.caller_raw();
    if env.client_object(caller) {
        env.request(Request::AreaTransitionBmp { caller, id, bmp });
    }
    Ok(Done::ok())
}

/// SetMapPinEnabled: the waypoint, the flag; a waypoint with a map note keeps it and
/// every player is told.
fn set_map_pin_enabled(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let waypoint = pop(stack.object(), POP_FAILED)?;
    let enabled = pop(stack.int(), POP_FAILED)?;
    if env.waypoint_with_note(waypoint) {
        env.request(Request::MapPinEnabled { waypoint, enabled });
    }
    Ok(Done::ok())
}

/// RevealMap: the point (a vector), the radius; the module's area map explores
/// everything for -1, the point's disk else.
fn reveal_map(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let point = pop(stack.vector(), POP_FAILED)?;
    let radius = pop(stack.int(), POP_FAILED)?;
    if env.module_map() {
        env.request(if radius == -1 { Request::RevealWholeMap } else { Request::RevealMapPoint { point, radius } });
    }
    Ok(Done::ok())
}

/// channel: the float times 255.0 truncated to an int (fistp, indefinite 0x80000000
/// for NaN and out of range), its low byte.
fn color_byte(v: f32) -> u32 {
    let x = f64::from(v) * 255.0;
    let i = if x.is_nan() || x >= 2_147_483_648.0 || x < -2_147_483_648.0 { i32::MIN } else { x.trunc() as i32 };
    i as u32 & 0xff
}

/// The packed fog color: blue << 16 | green << 8 | red.
pub fn pack_color([r, g, b]: [f32; 3]) -> u32 {
    color_byte(b) << 16 | color_byte(g) << 8 | color_byte(r)
}

/// SetAreaFogColor: the area object, the three floats (red, green, blue).
fn set_area_fog_color(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let area = pop(stack.object(), POP_FAILED)?;
    let r = pop(stack.float(), POP_FAILED)?;
    let g = pop(stack.float(), POP_FAILED)?;
    let b = pop(stack.float(), POP_FAILED)?;
    if env.area_exists(area) {
        env.request(Request::AreaFogColor { area, rgb: [r, g, b], packed: pack_color([r, g, b]) });
    }
    Ok(Done::ok())
}

/// EnableRendering: the object, the flag (0 hides the object's model). Only a change of
/// the object's does anything.
fn enable_rendering(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let object = pop(stack.object(), POP_FAILED)?;
    let enable = pop(stack.int(), POP_FAILED)?;
    if let Some(hidden) = env.rendering_hidden(object) {
        let wanted = enable == 0;
        if hidden != wanted {
            env.request(Request::Rendering { object, hidden: wanted });
        }
    }
    Ok(Done::ok())
}

/// EnableVideoEffect.
fn enable_video_effect(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let effect = pop(stack.int(), POP_FAILED)?;
    env.request(Request::VideoEffect { effect });
    Ok(Done::ok())
}

/// EnableRain: the flag; the weather object, when the client module has one, gets 100.0
/// for a nonzero flag and 0.0 else.
fn enable_rain(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let on = pop(stack.int(), POP_FAILED)?;
    if env.client_weather() {
        env.request(Request::Rain { intensity: if on == 0 { 0.0 } else { 100.0 } });
    }
    Ok(Done::ok())
}

/// SWMG_SetSpeedBlurEffect: the flag; the amount for an argument count over 1.
fn speed_blur(argc: i32, stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let on = pop(stack.int(), POP_FAILED)? != 0;
    let amount = if argc > 1 { Some(pop(stack.float(), POP_FAILED)?) } else { None };
    env.request(Request::SpeedBlur { on, amount });
    Ok(Done::ok())
}

/// PauseGame.
fn pause_game(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let paused = pop(stack.int(), POP_FAILED)?;
    env.request(Request::Paused { paused });
    Ok(Done::ok())
}

/// EndGame: the flag for an argument count over 0 (1 else); 60.0 seconds with a flag
/// 0.0 without.
fn end_game(argc: i32, stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let flag = if argc > 0 { pop(stack.int(), POP_FAILED)? } else { 1 };
    env.request(Request::EndGame { flag, seconds: if flag == 0 { 0.0 } else { 60.0 } });
    Ok(Done::ok())
}

/// StartCreditSequence: pops an integer and then a string (NWScript declares one
/// integer: the string comes off whatever lies below the call's arguments, and fails when it is no
/// string).
fn start_credit_sequence(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let flag = pop(stack.int(), POP_FAILED)?;
    let text = pop(stack.string(), POP_FAILED)?;
    let c = if flag != 0 { -1.0 } else { 0.0 };
    env.request(Request::CreditSequence { color: [c, c, c], text });
    Ok(Done::ok())
}

/// ShowTutorialWindow.
fn show_tutorial_window(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let number = pop(stack.int(), POP_FAILED)?;
    env.request(Request::TutorialWindow { number });
    Ok(Done::ok())
}

/// DisplayMessageBox: the string reference (-1 default is never used: the first pop is
/// not conditional); the icon name for an argument count over 1.
fn display_message_box(argc: i32, stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let strref = pop(stack.int(), POP_FAILED)?;
    let icon = if argc > 1 { pop(stack.string(), POP_FAILED)? } else { String::new() };
    if env.message_panel(false) {
        env.request(Request::MessageBox { strref, icon });
    }
    Ok(Done::ok())
}

/// DisplayDatapad: the placeable (the object is cast by -0x10 with no type test).
fn display_datapad(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let placeable = pop(stack.object(), POP_FAILED)?;
    if env.game_object(placeable) && env.message_panel(true) {
        env.request(Request::Datapad { placeable });
    }
    Ok(Done::ok())
}

/// ShowDemoScreen: a string and four integers; pushes nothing though it is declared
/// to return an int.
fn show_demo_screen(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let name = pop(stack.string(), POP_FAILED)?;
    let mut ints = [0; 4];
    for i in &mut ints {
        *i = pop(stack.int(), POP_FAILED)?;
    }
    env.request(Request::DemoScreen { name, ints });
    Ok(Done::ok())
}

/// PopUpGUIPanel: the player, the panel. PopUpDeathGUIPanel (554): the
/// player, the respawn and wait buttons, the help string reference and its text; its panel is 0.
fn pop_up_gui_panel(routine: u16, stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let player = pop(stack.object(), POP_FAILED)?;
    let (mut panel, mut respawn, mut wait, mut help_strref, mut help_text) = (0, 1, 1, 0, String::new());
    if routine == 388 {
        panel = pop(stack.int(), POP_FAILED)?;
    } else {
        respawn = pop(stack.int(), POP_FAILED)?;
        wait = pop(stack.int(), POP_FAILED)?;
        help_strref = pop(stack.int(), POP_FAILED)?;
        help_text = pop(stack.string(), POP_FAILED)?;
    }
    if player != INVALID {
        env.request(Request::PopUpPanel { player, panel, respawn: respawn != 0, wait: wait != 0, help_strref, help_text });
    }
    Ok(Done::ok())
}

/// ShowUpgradeScreen: the item always; the character for an argument count over 1; the
/// two flags over 2; the 2DA over 4.
fn show_upgrade_screen(argc: i32, stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let item = pop(stack.object(), POP_FAILED)?;
    let character = if argc > 1 { pop(stack.object(), POP_FAILED)? } else { INVALID };
    let (mut no_creation, mut no_upgrade) = (0, 0);
    if argc > 2 {
        no_creation = pop(stack.int(), POP_FAILED)?;
        no_upgrade = pop(stack.int(), POP_FAILED)?;
    }
    let background = if argc > 4 { pop(stack.string(), POP_FAILED)? } else { String::new() };
    env.request(Request::UpgradeScreen { item, character, no_creation, no_upgrade, background });
    Ok(Done::ok())
}

/// ShowChemicalUpgradeScreen.
fn show_chemical_upgrade_screen(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let character = pop(stack.object(), POP_FAILED)?;
    env.request(Request::ChemicalScreen { character });
    Ok(Done::ok())
}

/// ShowGalaxyMap.
fn show_galaxy_map(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let planet = pop(stack.int(), POP_FAILED)?;
    env.request(Request::GalaxyMap { planet });
    Ok(Done::ok())
}

/// min(x, 100) then max(that, -100), as OpenStore clamps the two percentages.
pub fn clamp_percent(x: i32) -> i32 {
    x.clamp(-100, 100)
}

/// OpenStore: the store, the player; the markup and markdown for an argument count over
/// 2 (0 else), each clamped to -100..100. A store the object resolves to gets them and opens.
fn open_store(argc: i32, stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let store = pop(stack.object(), POP_FAILED)?;
    let player = pop(stack.object(), POP_FAILED)?;
    let (mut markup, mut markdown) = (0, 0);
    if argc > 2 {
        markup = pop(stack.int(), POP_FAILED)?;
        markdown = pop(stack.int(), POP_FAILED)?;
    }
    let (markup, markdown) = (clamp_percent(markup), clamp_percent(markdown));
    if env.store(store) {
        env.request(Request::OpenStore { store, player, markup, markdown });
    }
    Ok(Done::ok())
}

/// StartNewModule: the module, the waypoint, two movie names; four more for an argument
/// count over 4 (empty names else, which are handed over all the same). A conversation or fade
/// showing starts a fade to black.
fn start_new_module(argc: i32, stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let module = pop(stack.string(), POP_FAILED)?;
    let waypoint = pop(stack.string(), POP_FAILED)?;
    let mut movies: [String; 6] = Default::default();
    movies[0] = pop(stack.string(), POP_FAILED)?;
    movies[1] = pop(stack.string(), POP_FAILED)?;
    if argc > 4 {
        for m in &mut movies[2..] {
            *m = pop(stack.string(), POP_FAILED)?;
        }
    }
    env.request(Request::StartNewModule { module, waypoint, movies });
    if env.gui_busy() {
        env.request(Request::StartGlobalFade);
    }
    Ok(Done::ok())
}

/// GetIsLiveContentAvailable: 1 to 6 name an alias "LIVE<n>"; one with a path is
/// available.
fn get_is_live_content_available(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let n = pop(stack.int(), POP_FAILED)?;
    let available = (1..=6).contains(&n) && env.live_alias(n);
    Ok(Done::int(available as i32))
}

/// YavinHackDoorClose: a door closes.
fn yavin_hack_door_close(stack: &mut dyn Stack, env: &mut dyn Presentation) -> R {
    let door = pop(stack.object(), POP_FAILED)?;
    if env.door(door) {
        env.request(Request::DoorClosed { door });
    }
    Ok(Done::ok())
}
