//! The client as the door and placeable message handlers meet it (`door_apply`, `placeable_apply`): the questions
//! they ask and branch on are [`ObjectHost`]'s methods, the stores and the calls that change the client are
//! [`ObjStep`]s, in the game's order (the shape of `creature_apply`'s `LifeHost`).

pub const DOORTYPES: u32 = 0x28;
pub const GENERICDOORS: u32 = 0x2c;
pub const PLACEABLES: u32 = 0x30;
/// : traps.2da.
pub const TRAPS: u32 = 0x48;

/// The double at the tints divide by.
pub const TINT_SCALE: f64 = 255.0;
/// The doubles at and (the floats 0.16 and 0.1 widened): what a "Chemical" and a "Plasteel" model
/// add to a placeable's tint.
pub const CHEMICAL: f64 = 0.16f32 as f64;
pub const PLASTEEL: f64 = 0.1f32 as f64;

/// What `GetModule` gives the handlers: the module's (the area, 0 for none) and that area's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModuleArea {
    pub area: u32,
    pub area_188: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ServerPlaceable {
    pub f498: u32,
    pub f49c: u32,
    pub creature: u32,
    pub has_creature: u32,
}

/// What a client object is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `allocator(0x148)` and `CSWCDoor::CSWCDoor`.
    Door,
    /// `allocator(0x154)` and `CSWCPlaceable::CSWCPlaceable`.
    Placeable,
    /// `allocator(0x17c)` and `CSWCAreaOfEffectObject::CSWCAreaOfEffectObject`.
    AreaOfEffect,
    /// `allocator(0x110)` and `CSWCMapPin::CSWCMapPin`.
    MapPin,
    /// `allocator(0x14c)` and `CSWCTrigger::CSWCTrigger` (and, the vertex count and array
    /// start at 0).
    Trigger,
}

/// A store or a call of the handlers, in their order. Stores and object calls act on the record's object (after
/// `New`, on the one just made).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjStep {
    /// A DWORD store at the offset.
    Set { at: u32, value: u32 },
    /// A BYTE store at the offset.
    SetByte { at: u32, value: u8 },
    /// A BYTE store of a local the handler never wrote (the door's when its record names a door type: the
    /// exe stores stack leftovers). A host leaves the field as it is.
    Uninitialized { at: u32 },
    /// `CExoString::operator=` into the object's CExoString at the offset.
    Text { at: u32, text: Vec<u8> },
    New(Kind),
    /// dispatch table `(&resref, 0xff, kind)`: the model (`kind` 5 for a door, 10 for a placeable).
    LoadModel { resref: [u8; 16], kind: u32 },
    SetId(u32),
    SetArea(u32),
    JoinArea(u32),
    /// `GetClientAIMaster->AddObject(object)`.
    AddToAiMaster,
    /// `CSWCObject::SetObjectVisibilityOnSetArea(area)` (0x7f1c00).
    VisibilityOnSetArea(u32),
    DoorOpenState(u32),
    DoorAnimation(u16),
    AreaTransition(u32),
    HitcheckIgnore(u32),
    HitcheckRemove(u32),
    /// The model's (dispatch table `(0xff, 1)`) `(1, r, g, b)`: the bits of the three floats.
    Tint([u32; 3]),
    /// `CSWCObject::SetDesiredFadeState(a, b, c, d)` (0x7f1650) and `SetFadeState(a)` (0x7f18c0).
    DesiredFade([u32; 4]),
    Fade(u32),
    /// `void_return(n)`.
    VoidReturn(u32),
    PlaceableAppearance(u32),
    LoadLight,
    /// dispatch table `(animation, 0, 0)`.
    Animate(u16),
    /// dispatch table `(1, 1, &resref)`, the resref of "DEFAULT" (which lowercases it).
    DefaultTexture,
    TakeModel,
    LoopingAnimation(u16),
    RemoveCreatureFromAi,
    /// The deleted object's (or creature's) dispatch table +0 `(1)`: its destructor.
    Destroy,
    /// dispatch table `(&position)` (a map pin's).
    SetPosition([u32; 3]),
    /// on the area: the map pin joins it.
    AddMapPin,
    /// on the in-game GUI (the quickbar message).
    QuickbarRefresh,
    /// `CSWCCreature::PlaySoundSetSound(sound, 1)`.
    PlaySoundSet(u32),
    /// on the in-game GUI (the info popup).
    InfoPopup { id: u32, value: u32 },
    /// The trigger's vertex array: `allocator(count * 12)` zeroed, its address and `count`.
    Vertices { count: u32 },
    /// Vertex `index` of the array (the bits of x, y and z).
    Vertex { index: u32, xyz: [u32; 3] },
    TriggerCursor(u32),
    AddToRenderList(u32),
    DisplayTrigger(u32),
    SpecialDisplay(u32),
    RemoveFromRenderList,
    TriggerHilite(u32),
    FireAndForget(u32),
    OneShotSound { resref: [u8; 16], position: [u32; 3] },
}

/// The client as the door and placeable handlers meet it.
pub trait ObjectHost {
    /// `GetModule`; None without a module.
    fn module(&mut self) -> Option<ModuleArea>;
    /// `C2DA::GetCExoStringEntry(row, column)` and `GetINTEntry` on the table at `table` in the 2DA list: None when
    /// not found (the output is left as it was).
    fn string_entry(&mut self, table: u32, row: u32, column: &'static str) -> Option<Vec<u8>>;
    fn int_entry(&mut self, table: u32, row: u32, column: &'static str) -> Option<i32>;
    fn find_door(&mut self, id: u32) -> bool;
    fn find_placeable(&mut self, id: u32) -> bool;
    fn find_object(&mut self, id: u32) -> bool;
    /// `GetGameObjectArray->AddExternalObject(&id, object, 1)`: the BYTE it answers (0 is success).
    fn add_external_object(&mut self, id: u32) -> u8;
    /// `GetGameObjectArray->Delete(id, &object)`: the BYTE it answers and whether it gave an object.
    fn delete_object(&mut self, id: u32) -> (u8, bool);
    /// The deleted object's dispatch table is not null.
    fn deleted_cast(&mut self) -> bool;
    /// The found object's dispatch table (AsSWCPlaceable) is not null.
    fn as_placeable(&mut self) -> bool;
    /// The client options' (low gore).
    fn low_gore(&mut self) -> bool;
    /// The client app's +8 (the server app) is not null.
    fn server_app(&mut self) -> bool;
    /// `CServerExoApp::ClientToServerObjectId`, `GetPlaceableByGameObjectID`, `CClientExoAppInternal::ServerToClientObjectId`.
    fn client_to_server(&mut self, id: u32) -> u32;
    fn server_placeable(&mut self, id: u32) -> Option<ServerPlaceable>;
    fn server_to_client(&mut self, id: u32) -> u32;
    /// `GetCreatureByGameObjectID(id)` finds a creature; that creature's `GetProperty0x68` is not null; its looping
    /// animation; its +4.
    fn find_creature(&mut self, id: u32) -> bool;
    fn creature_model(&mut self) -> bool;
    fn creature_looping_animation(&mut self) -> u16;
    fn creature_id(&mut self) -> u32;
    /// on the area.
    fn area_has(&mut self, id: u32) -> bool;
    fn server_tint(&mut self) -> Option<(u8, u32)>;
    /// dispatch table `(0xff, 1)` gives a model.
    fn gob(&mut self) -> bool;
    /// dispatch table : the object's model name (a CExoString).
    fn model_text(&mut self) -> Vec<u8>;
    /// on the new area of effect (its vfx_persistent.2da row) succeeds.
    fn aoe_load(&mut self, kind: u32) -> bool;
    /// 's object type BYTE (+8), None when it finds none.
    fn object_type(&mut self, id: u32) -> Option<u8>;
    /// The module area's.
    fn area_108(&mut self) -> u32;
    /// `HandleServerToPlayerDebugInfo_Creature`, `_Item` or `_Placeable` of the
    /// object (by its type 5, 6 or 9): the answer it returns.
    fn debug_info(&mut self, object_type: u8, id: u32) -> u32;
    /// `CClientExoApp::GetInGameGui` is not null.
    fn in_game_gui(&mut self) -> bool;
    /// `CClientExoApp::GetTriggerByGameObjectID` finds one.
    fn find_trigger(&mut self, id: u32) -> bool;
    /// The deleted object's dispatch table is not null (the trigger's 'D' record).
    fn deleted_trigger(&mut self) -> bool;
    /// The global at (`SpecialDisplayTrigger`'s argument).
    fn special_display(&mut self) -> u32;
    /// A DWORD load from the object.
    fn load(&mut self, at: u32) -> u32;
    fn step(&mut self, step: ObjStep);
}

/// `CResRef::operator=(CExoString)`: the first 16 bytes (up to the NUL), lowercased, zero padded.
pub fn resref(text: &[u8]) -> [u8; 16] {
    let mut r = [0u8; 16];
    let text = text.split(|&b| b == 0).next().unwrap_or(&[]);
    for (o, &b) in r.iter_mut().zip(text) {
        *o = b.to_ascii_lowercase();
    }
    r
}

/// The tint's three floats from the colour DWORD (`fild`, `fdiv 255.0`, `fstp` to a float).
pub fn tint(colour: u32) -> [f32; 3] {
    let c = |shift: u32| (f64::from((colour >> shift) & 0xff) / TINT_SCALE) as f32;
    [c(0), c(8), c(16)]
}

/// The bits of the tint step.
pub fn tint_bits(t: [f32; 3]) -> [u32; 3] {
    t.map(f32::to_bits)
}

/// `strstr(text, needle) != NULL` on the text up to its NUL.
pub fn contains(text: &[u8], needle: &[u8]) -> bool {
    let text = text.split(|&b| b == 0).next().unwrap_or(&[]);
    text.windows(needle.len()).any(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resref_lowercases_and_cuts_at_sixteen() {
        assert_eq!(&resref(b"DOR_LHR01")[..10], b"dor_lhr01\0");
        assert_eq!(resref(b"ABCDEFGHIJKLMNOPQRST"), *b"abcdefghijklmnop");
        assert_eq!(resref(b""), [0; 16]);
    }

    #[test]
    fn tint_divides_each_byte() {
        assert_eq!(tint(0x00ff_80_00), [0.0, (128.0f64 / 255.0) as f32, 1.0]);
        assert!(contains(b"plc_ChemicalBox", b"Chemical"));
        assert!(!contains(b"plc_Chemi", b"Chemical"));
    }
}
