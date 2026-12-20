//! The objects, as the engine lays them out (the Rust structs carry the offsets in their comments):

// The functions take the game's arguments, many of them.
#![allow(clippy::too_many_arguments)]

pub mod behavior;
pub mod fire;
pub mod follower;
pub mod game;
pub mod gunbank;
pub mod load;
pub mod math;
pub mod object;
pub mod objects;
pub mod physics;
pub mod play;
pub mod world;

#[cfg(test)]
mod tests;

pub use math::{Q4, State6, V3};

/// A scene object the host made (a Gob or CAurObject): the game's pointer, or the host's handle.
/// 0 is none.
pub type Gob = u32;
/// A scene behaviour (CAurBehavior) the host answers for a Gob.
pub type Behavior = u32;

/// Gob::PlayAnimation's flags the minigame passes.
pub mod flags {
    /// The track animation of a follower with one loop.
    pub const TRACK_ONCE: u32 = 0x11;
    /// The track animation of a follower that loops (or loops forever).
    pub const TRACK_LOOPING: u32 = 0x14;
}

/// A part of a Gob's model (a Part / CAurPart).
pub type Part = u32;
/// A sound source the host made (a CExoSoundSource).
pub type Sound = u32;

/// The callbacks the minigame registers on Gobs (dispatch table, RegisterCallBack(function, event
/// data, 9999.0, 0)): the function and its data. The host hands them back to `World::callback`
/// with the Gob and the event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Callback {
    /// on "starttrack": the follower (its id) takes the track's start.
    StartTrack(u32),
    /// OnAnimKeyEvent on "*": the follower's animation events.
    AnimKey(u32),
    /// on "ReportKey": nothing.
    ReportKey,
    /// on "donedie": a dying follower's model finished.
    ModelDied(u32),
    /// _InternalDeleteHelper on "doneexplode": the Gob deleted.
    DeleteGob,
    /// FireGunCallback on "*": a gun bank's (its index) gun events.
    FireGun(usize),
    /// on "donedie": a gun bank's gun finished dying.
    GunDied(usize),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hit {
    pub position: V3,
    pub normal: V3,
    pub part: String,
}

/// What the minigame reaches outside its classes. Each method is one call of the game's, named
/// after it; the comments give the dispatch table slot or the address. Every method has a default that does
/// nothing and answers none (a host without a scene, sounds or scripts).
#[allow(unused_variables)]
pub trait Host {
    /// Gob dispatch table, PlayAnimation(name, speed, flags, 0.0): whether the animation exists.
    fn play_animation(&mut self, gob: Gob, name: Option<&str>, speed: f32, flags: u32) -> bool {
        false
    }
    /// Gob dispatch table, GetBehavior(kind) (-1 any): the behaviour, or none.
    fn behavior(&mut self, gob: Gob, kind: u32) -> Option<Behavior> {
        None
    }
    /// CAurBehavior dispatch table, GetType.
    fn behavior_type(&mut self, behavior: Behavior) -> u32 {
        0
    }
    /// The attach behaviour's translation written.
    fn set_behavior_translation(&mut self, behavior: Behavior, translation: V3) {}
    /// NewCAurObject(name, "", 0, 0): a new Gob of the model (0: none).
    fn new_object(&mut self, model: &str) -> Gob {
        0
    }
    /// Gob dispatch table +0 (the deleting destructor, 1).
    fn delete_object(&mut self, gob: Gob) {}
    /// Gob dispatch table : the model's name.
    fn object_name(&mut self, gob: Gob) -> String {
        String::new()
    }
    /// Gob dispatch table, RegisterCallBack(function, event, data, 9999.0, 0).
    fn register_callback(&mut self, gob: Gob, event: &str, callback: Callback) {}
    /// Gob dispatch table : AttachToScene.
    fn attach_to_scene(&mut self, gob: Gob, scene: u32) {}
    /// Gob dispatch table : attached to the parent's hook part with the attach type ((0, None, 0)
    /// detaches).
    fn attach(&mut self, gob: Gob, parent: Gob, hook: Option<&str>, kind: u32) {}
    /// Gob::AttachToPart(parent, part, 0).
    fn attach_to_part(&mut self, gob: Gob, parent: Gob, part: Part) {}
    /// Gob dispatch table (0): taken out of the scene.
    fn detach(&mut self, gob: Gob) {}
    fn set_position(&mut self, gob: Gob, p: V3) {}
    fn set_orientation(&mut self, gob: Gob, q: Q4) {}
    fn position(&mut self, gob: Gob) -> V3 {
        [0.0; 3]
    }
    fn orientation(&mut self, gob: Gob) -> Q4 {
        [1.0, 0.0, 0.0, 0.0]
    }
    fn last_position(&mut self, gob: Gob) -> V3 {
        [0.0; 3]
    }
    /// Gob dispatch table : GetPart(name).
    fn part(&mut self, gob: Gob, name: &str) -> Option<Part> {
        None
    }
    /// Part dispatch table (the position's address, the identity quaternion's): the part's position
    /// in its model.
    fn part_position(&mut self, part: Part) -> V3 {
        [0.0; 3]
    }
    /// Gob dispatch table with EnumGunAttachPoints: the parts whose names start with
    /// "gunbank", each with its name.
    fn gun_attach_points(&mut self, gob: Gob) -> Vec<(Part, String)> {
        Vec::new()
    }
    /// Gob dispatch table (part, from, to, 0, the hit record): whether the segment hits the part's
    /// geometry, and what the hit record holds then.
    fn hit_check(&mut self, gob: Gob, part: Part, from: V3, to: V3) -> Option<Hit> {
        None
    }
    /// Gob dispatch table (name, &position, &orientation): a part's world frame by name.
    fn part_world(&mut self, gob: Gob, name: &str) -> Option<(V3, Q4)> {
        None
    }
    /// Gob dispatch table : the scene the Gob is in.
    fn scene_of(&mut self, gob: Gob) -> u32 {
        0
    }
    /// Gob::SetBehavior: one of the minigame's behaviours (its index in the world's), or none.
    fn set_behavior(&mut self, gob: Gob, behavior: Option<usize>) {}
    /// What `set_behavior` just set is of this kind. A call of
    /// this crate's, not of the game's: the engine asks the behaviour; a host with its own records of the Gobs is told here.
    fn set_behavior_kind(&mut self, gob: Gob, kind: u32) {}
    /// Gob::SetBehavior with a new CAurBehaviorAttach on the parent's part (CSWMGTargettingGunBank::Die).
    fn attach_behavior(&mut self, gob: Gob, parent: Gob, part: Part) {}
    /// Gob dispatch table on an obstacle's model a bullet hit.
    fn obstacle_hit(&mut self, gob: Gob) {}
    /// on the virtual machine (name, object id, 1): the script run for the minigame
    /// object.
    fn run_script(&mut self, script: &str, object: u32) {}
    /// CExoSound::PlayOneShotSound(name, group, 0, volume, 0, 0).
    fn play_sound(&mut self, name: &str, group: u8, volume: u8) {}
    /// CExoSound::Play3DOneShotSound(name, position, 0, group, 0, 0, 0, 0).
    fn play_sound_3d(&mut self, name: &str, position: V3, group: u8) {}
    /// A sound source (CExoSoundSource::CExoSoundSource(name)).
    fn new_sound(&mut self, name: &str) -> Sound {
        0
    }
    /// The source's resource changed (SetResRef(name, 1)).
    fn sound_resref(&mut self, sound: Sound, name: &str) {}
    /// Set3D(1), SetPosition(position, 0), SetVolume(volume), SetPriorityGroup(group).
    fn sound_setup(&mut self, sound: Sound, position: V3, volume: u8, group: u8) {}
    fn sound_position(&mut self, sound: Sound, position: V3) {}
    fn sound_volume(&mut self, sound: Sound, volume: u8) {}
    fn sound_looping(&mut self, sound: Sound) {}
    fn sound_play(&mut self, sound: Sound) {}
    /// CExoSoundSource::IsHardwarePlayingSoundPleaseDontUseThis.
    fn sound_playing(&mut self, sound: Sound) -> bool {
        false
    }
    /// The source stopped (its Decref).
    fn sound_stop(&mut self, sound: Sound) {}
    /// The source deleted.
    fn delete_sound(&mut self, sound: Sound) {}
    /// CSWCModule::GetModuleName.
    fn module_name(&mut self) -> String {
        String::new()
    }
    /// The area's scene.
    fn area_scene(&mut self, area: u32) -> u32 {
        0
    }
    /// on the area: the room at a position (0 none).
    fn room_at(&mut self, area: u32, position: V3) -> u32 {
        0
    }
    fn scene_room(&mut self, scene: u32, room: u32) {}
    /// The camera's dispatch table with a new CAurBehaviorAttach (the camera's Aurora object, the
    /// model, the part).
    fn camera_attach_behavior(&mut self, camera: u32, gob: Gob, part: Part) {}
    /// The camera's dispatch table (the model, the hook part's name, 0).
    fn camera_attach_hook(&mut self, camera: u32, gob: Gob, hook: &str) {}
    fn camera_clip(&mut self, camera: u32, near: f32, far: f32) {}
    fn camera_view_angle(&mut self, camera: u32, angle: f32) {}
    /// CSWGlobalVariableTable::SetValueBoolean.
    fn set_global_boolean(&mut self, name: &str, value: bool) {}
    /// CExoStreamingSoundSource::Play(name, 8, 0, 1, 0) on the minigame's music.
    fn play_music(&mut self, name: &str) {}
    /// on the game's CResHelper<CResARE> member (the constructor): the area's resource (its resref is
    /// at the area's ) kept for the game.
    fn area_resource(&mut self, area: u32) {}
    /// ~CResHelper<CResARE> (the destructor): that resource let go.
    fn release_area_resource(&mut self) {}
    /// CExoStreamingSoundSource(1) and SetLooping(1): the minigame's music source (1 for a host that keeps none).
    fn new_music(&mut self) -> u32 {
        1
    }
    /// ~CExoStreamingSoundSource and the free of its block.
    fn delete_music(&mut self, music: u32) {}
    /// The party table's six swoop upgrades' "level" (swoopupgrade.2da, C2DA::GetINTEntry).
    fn swoop_upgrade_level(&mut self, i: usize) -> i32 {
        0
    }
    /// on the module's area walkmesh: whether the segment hits the world.
    fn world_hit(&mut self, from: V3, to: V3) -> bool {
        false
    }
    fn area_walk_whole(&mut self, bullet: Gob) -> Option<Option<u32>> {
        let _ = bullet;
        None
    }
    /// CSWSArea::GetFirstObjectInArea on the module's area (CServerExoApp::GetModule, CSWSModule::GetArea): the
    /// first server object's id, or none. walk of 107PER's turret starts here.
    fn first_area_object(&mut self) -> Option<u32> {
        None
    }
    /// CSWSArea::GetNextObjectInArea (the id the walk is at): the next one's, or none.
    fn next_area_object(&mut self, after: u32) -> Option<u32> {
        None
    }
    /// CClientExoAppInternal::ServerToClientObjectId.
    fn server_to_client_id(&mut self, server: u32) -> u32 {
        0
    }
    /// : the client's object for a client id (0: none).
    fn client_object(&mut self, id: u32) -> u32 {
        0
    }
    /// A client object's dispatch table (AsCreature) and (AsPlaceable): the creature or placeable it is (0: neither).
    fn as_creature(&mut self, object: u32) -> u32 {
        0
    }
    fn as_placeable(&mut self, object: u32) -> u32 {
        0
    }
    /// CSWCCreature::GetServerCreature (0: none) and the server creature's word.
    fn server_creature(&mut self, creature: u32) -> u32 {
        0
    }
    fn server_creature_word_11ac(&mut self, server_creature: u32) -> u32 {
        0
    }
    /// A creature's or placeable's dispatch table (0xff, 1): its model's Gob (0: none).
    fn object_gob(&mut self, object: u32) -> Gob {
        0
    }
    /// A model Gob's dispatch table (the bullet's last position, its position, 0, a fresh hit record): whether the
    /// bullet's last step hits the model.
    fn model_hit(&mut self, gob: Gob, from: V3, to: V3) -> bool {
        false
    }
    /// The script event 0xb with the bullet's damage posted to a server object (CScriptEvent made, SetInteger(0, damage),
    /// CServerAIMaster::AddEventDeltaTime(0, 0, the object, the object, 10, the event)).
    fn post_bullet_damage(&mut self, object: u32, damage: i32) {}
    /// The CRT's rand.
    fn rand(&mut self) -> i32 {
        0
    }
}
