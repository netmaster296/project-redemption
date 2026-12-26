use crate::INVALID;

/// What a forwarder does with the internal object (`[this + 4]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Answers the internal's dword at the offset.
    Field(u32),
    /// Answers the internal's word at the offset.
    Half(u32),
    /// Writes its one argument to the internal's dword at the offset.
    Store(u32),
    /// Answers the address of the internal's member at the offset.
    Member(u32),
    /// Calls the function at the address on the internal object with its own arguments, as they
    /// came, and answers what it answers.
    Call(u32),
    /// The same, answering its first argument (the caller's out object the callee filled).
    CallOut(u32),
    /// `CExoString::operator=(const CExoString &)` on the internal's string at the
    /// offset, from its argument.
    SetString(u32),
    /// `CExoString::CExoString(const CExoString &)` of the internal's string at the
    /// offset into its argument, which it answers.
    GetString(u32),
    Custom,
}

/// One member of CServerExoApp.
#[derive(Clone, Copy, Debug)]
pub struct Forwarder {
    pub address: u32,
    pub name: &'static str,
    /// The bytes its `ret` pops (the stack arguments × 4).
    pub pops: u16,
    pub kind: Kind,
    /// For `Kind::standalone`, the standalone flow's name in this module.
    pub handler: &'static str,
}

macro_rules! forwarders {
    ($($address:literal $name:literal ret $pops:literal $kind:ident $(($arg:literal))? $(=> $handler:ident)?;)*) => {
        pub const FORWARDERS: &[Forwarder] = &[
            $(Forwarder { address: $address, name: $name, pops: $pops, kind: forwarders!(@kind $kind $(($arg))?), handler: forwarders!(@handler $($handler)?) },)*
        ];
    };
    (@kind Custom) => { Kind::Custom };
    (@kind $kind:ident ($arg:literal)) => { Kind::$kind($arg) };
    (@handler) => { "" };
    (@handler $handler:ident) => { stringify!($handler) };
}

forwarders! {
    0x0051_bc20 "CServerExoApp::CServerExoApp" ret 0 Custom => construct;
    0x0051_bcc0 "CServerExoApp::GetFPS" ret 0 Custom => fps;
    0x0051_bce0 "CServerExoApp::~CServerExoApp" ret 0 Custom => destruct;
    0x0051_bd40 "CServerExoApp::GetServerInfo" ret 0 Field(0x1_0004);
    0x0051_bd60 "CServerExoApp::GetModuleDescription" ret 0 Custom => module_description;
    0x0051_bd90 "CServerExoApp::GetModule" ret 0 Call(0x0052_f4c0);
    0x0051_bdb0 "CServerExoApp::" ret 4 CallOut(0x0052_f5a0);
    0x0051_bdf0 "CServerExoApp::SaveGame" ret 0x10 Call(0x0052_f610);
    0x0051_be20 "CServerExoApp::, (the save folder names)" ret 0x10 Call(0x0052_fb80);
    0x0051_be50 "CServerExoApp::SetMoveToModulePending" ret 4 Store(0x1_0080);
    0x0051_be80 "CServerExoApp::GetMoveToModulePending" ret 0 Field(0x1_0080);
    0x0051_bea0 "CServerExoApp::SetMoveToModuleString" ret 4 SetString(0x1_0084);
    0x0051_bed0 "CServerExoApp::" ret 4 Store(0x1_00bc);
    0x0051_bf00 "CServerExoApp::GetModuleChangeInProgress" ret 0 Field(0x1_00b4);
    0x0051_bf20 "CServerExoApp::SetModuleChangeInProgress" ret 4 Store(0x1_00b4);
    0x0051_bf50 "CServerExoApp::SetAutoSavePending" ret 4 Store(0x1_00b8);
    0x0051_bf80 "CServerExoApp::GetAutoSavePending" ret 0 Field(0x1_00b8);
    0x0051_bfa0 "CServerExoApp::SetMoveToModuleStartWaypoint" ret 4 SetString(0x1_008c);
    0x0051_bfd0 "CServerExoApp::GetMoveToModuleStartWaypoint" ret 4 GetString(0x1_008c);
    0x0051_c010 "CServerExoApp::LoadCharacterStart" ret 0x20 Call(0x0053_08b0);
    0x0051_c060 "CServerExoApp::" ret 8 Call(0x0053_0ec0);
    0x0051_c080 "CServerExoApp::GetObjectArray" ret 0 Field(0x1_005c);
    0x0051_c0a0 "CServerExoApp::GetGameObject" ret 4 Custom => game_object;
    0x0051_c0e0 "CServerExoApp::GetItemByGameObjectID" ret 4 Call(0x0053_7b00);
    0x0051_c100 "CServerExoApp::GetCreatureByGameObjectID" ret 4 Call(0x0053_7b70);
    0x0051_c120 "CServerExoApp::GetAreaByGameObjectID" ret 4 Call(0x0053_7be0);
    0x0051_c140 "CServerExoApp::GetTriggerByGameObjectID" ret 4 Call(0x0053_7cc0);
    0x0051_c160 "CServerExoApp::GetPlaceableByGameObjectID" ret 4 Call(0x0053_7d30);
    0x0051_c180 "CServerExoApp::" ret 4 Call(0x0053_7fd0);
    0x0051_c1a0 "CServerExoApp::GetDoorByGameObjectID" ret 4 Call(0x0053_7da0);
    0x0051_c1c0 "CServerExoApp::" ret 4 Call(0x0053_7e10);
    0x0051_c1e0 "CServerExoApp::GetWaypointByGameObjectID" ret 4 Call(0x0053_7e80);
    0x0051_c200 "CServerExoApp::GetEncounterByGameObjectID" ret 4 Call(0x0053_7ef0);
    0x0051_c220 "CServerExoApp::" ret 4 Call(0x0053_7f60);
    0x0051_c240 "CServerExoApp::" ret 4 Call(0x0053_8040);
    0x0051_c260 "CServerExoApp:: (return_zero on the internal object)" ret 0 Call(0x0045_58a0);
    0x0051_c280 "CServerExoApp::GetServerAIMaster" ret 0 Field(0x1_0044);
    0x0051_c2a0 "CServerExoApp::GetPlayerList" ret 0 Field(0x1_0064);
    0x0051_c2c0 "CServerExoApp::GetNetLayer" ret 0 Field(0x1_0040);
    0x0051_c2e0 "CServerExoApp::GetSWSMessage" ret 0 Field(0x1_0010);
    0x0051_c300 "CServerExoApp::GetSysAdminList" ret 0 Field(0x1_0068);
    0x0051_c320 "CServerExoApp::GetServerMode" ret 0 Half(0x1_0008);
    0x0051_c350 "CServerExoApp::GetActiveTimer" ret 4 Call(0x0053_8e00);
    0x0051_c370 "CServerExoApp::GetWorldTimer [GetWorldTimer]" ret 0 Field(0x1_0048);
    0x0051_c390 "CServerExoApp::GetTimestopTimer" ret 0 Field(0x1_004c);
    0x0051_c3b0 "CServerExoApp::GetPauseTimer" ret 0 Field(0x1_0050);
    0x0051_c3d0 "CServerExoApp::SetDebugMode" ret 4 Store(0x1_006c);
    0x0051_c400 "CServerExoApp::GetDebugMode" ret 0 Field(0x1_006c);
    0x0051_c420 "CServerExoApp::HandleMessage" ret 0x10 Call(0x0053_14e0);
    0x0051_c450 "CServerExoApp::Initialize" ret 0 Call(0x0053_15a0);
    0x0051_c470 "CServerExoApp::MainLoop" ret 0 Call(0x0053_3830);
    0x0051_c490 "CServerExoApp::PlayerListChange [SchedulerResourceManagement::Statistics]" ret 0xc Call(0x0053_5c30);
    0x0051_c4c0 "CServerExoApp::ContinueMessageProcessing" ret 0 Call(0x0053_7830);
    0x0051_c4e0 "CServerExoApp::Shutdown" ret 8 Call(0x0053_7870);
    0x0051_c500 "CServerExoApp::UnloadModule" ret 0 Call(0x0053_15e0);
    0x0051_c520 "CServerExoApp::LoadModule" ret 8 Call(0x0053_1c50);
    0x0051_c540 "CServerExoApp::" ret 0 Call(0x0053_61d0);
    0x0051_c560 "CServerExoApp::GetPlayerListString" ret 4 CallOut(0x0053_84b0);
    0x0051_c5a0 "CServerExoApp::GetConnectionLib" ret 0 Field(0x1_0058);
    0x0051_c5c0 "CServerExoApp::StartServices" ret 4 Call(0x0053_63a0);
    0x0051_c5e0 "CServerExoApp::StopServices" ret 0 Call(0x0053_6c10);
    0x0051_c600 "CServerExoApp::GetClientObjectByObjectId" ret 4 Call(0x0052_f330);
    0x0051_c620 "CServerExoApp::" ret 8 Call(0x0052_f3d0);
    0x0051_c650 "CServerExoApp::InitiateModuleForPlayer" ret 4 Call(0x0053_56d0);
    0x0051_c670 "CServerExoApp::MovePlayerToArea" ret 4 Call(0x0053_5a10);
    0x0051_c690 "CServerExoApp::GetFactionOfObject" ret 8 Call(0x0053_8320);
    0x0051_c6b0 "CServerExoApp::TogglePauseState" ret 4 Call(0x0053_8c20);
    0x0051_c6d0 "CServerExoApp::" ret 4 Call(0x0053_9dc0);
    0x0051_c6f0 "CServerExoApp::IsInjured" ret 4 Custom => is_injured;
    0x0051_c720 "CServerExoApp::GetPauseState" ret 4 Call(0x0053_8cd0);
    0x0051_c740 "CServerExoApp::GetActivePauseState" ret 0 Call(0x0053_8dc0);
    0x0051_c760 "CServerExoApp::SetPauseState" ret 8 Call(0x0053_8ed0);
    0x0051_c790 "CServerExoApp::" ret 8 Call(0x0053_93b0);
    0x0051_c7c0 "CServerExoApp::" ret 8 Call(0x0053_94c0);
    0x0051_c7f0 "CServerExoApp::" ret 0 Call(0x0053_9600);
    0x0051_c810 "CServerExoApp::ResolvePlayerByFirstName" ret 4 Call(0x0053_9650);
    0x0051_c830 "CServerExoApp::GetDifficultyOption" ret 4 Call(0x0053_97c0);
    0x0051_c850 "CServerExoApp::" ret 4 Call(0x0053_9800);
    0x0051_c870 "CServerExoApp::GetFirstPCObject" ret 0 Call(0x0053_9bb0);
    0x0051_c890 "CServerExoApp::GetGlobalVariableTable" ret 0 Member(0x1_00fc);
    0x0051_c8b0 "CServerExoApp::ClientToServerObjectId" ret 4 Call(0x0053_9d30);
    0x0051_c8d0 "CServerExoApp::GetPartyTable" ret 0 Member(0x1_f0b4);
    0x0051_c8f0 "CServerExoApp::GetPlayerCreatureId" ret 0 Call(0x0053_9d60);
    0x0051_c910 "CServerExoApp::TestDirectLine" ret 0x20 Custom => test_direct_line;
    0x0051_c9f0 "CServerExoApp::GetCreaturePathfindInformation" ret 4 Custom => creature_pathfind_information;
    0x0051_ca40 "CServerExoApp::ComputeHeight" ret 0xc Custom => compute_height;
    0x0051_caa0 "CServerExoApp::UpDatePlayerPosition" ret 0xc Custom => update_player_position;
    0x0051_cae0 "CServerExoApp::UpdateSubareasOnMoveTo [SchedulerResourceManagement::Statistics]" ret 0xc Call(0x0053_9e30);
    0x0051_cb10 "CServerExoApp::ClearAllActions" ret 4 Custom => clear_all_actions;
    0x0051_cba0 "CServerExoApp:: (the combat round's actions removed)" ret 4 Custom => remove_combat_actions;
    0x0051_cbe0 "CServerExoApp::IsActionsPending" ret 4 Call(0x0053_9f30);
    0x0051_cc00 "CServerExoApp::" ret 0xc Custom => room_at;
    0x0051_cc60 "CServerExoApp::CreatureAcquireItem" ret 8 Call(0x0053_9f80);
    0x0051_cc80 "CServerExoApp::GetFactionManager" ret 0 Field(0x1_0054);
    0x0051_cca0 "CServerExoApp::SetLastConversation" ret 4 SetString(0x1_f314);
    0x0051_ccd0 "CServerExoApp::GetLastConversation" ret 4 GetString(0x1_f314);
    0x0051_cd10 "CServerExoApp::SetActionConversation" ret 4 Store(0x1_f31c);
    0x0051_cd40 "CServerExoApp::GetActionConversation" ret 0 Field(0x1_f31c);
    0x0051_cd60 "CServerExoApp::SetIgnoreConversationStartRange" ret 4 Store(0x1_f320);
    0x0051_cd90 "CServerExoApp::TestSafeLocation" ret 8 Call(0x0053_a7e0);
    0x0051_cdb0 "CServerExoApp::ComputeSafeLocation" ret 0x14 Call(0x0053_a840);
    0x0051_cde0 "CServerExoApp::GetLoadFromSaveGame" ret 0 Field(0x1_00c4);
    0x0051_ce00 "CServerExoApp::SetLoadFromSaveGame" ret 4 Store(0x1_00c4);
    0x0051_ce30 "CServerExoApp::" ret 0 Field(0x1_00d8);
    0x0051_ce50 "CServerExoApp::" ret 4 Store(0x1_00d8);
    0x0051_ce80 "CServerExoApp::" ret 4 Store(0x1_007c);
    0x0051_ceb0 "CServerExoApp::" ret 8 CallOut(0x0053_aae0);
    0x0051_cee0 "CServerExoApp::" ret 0 Call(0x0052_f570);
    0x0051_cf00 "CServerExoApp::" ret 0 Call(0x0053_7c90);
    0x0051_cf20 "CServerExoApp:: [SchedulerResourceManagement::Statistics]" ret 0xc Call(0x0053_aea0);
    0x0051_cf50 "CServerExoApp::SetMoveToPausedCalendarDay" ret 4 Store(0x1_00b0);
    0x0051_cf80 "CServerExoApp::GetMoveToPausedCalendarDay" ret 0 Field(0x1_00b0);
    0x0051_cfa0 "CServerExoApp::SetMoveToPausedTimeOfDay" ret 4 Store(0x1_00ac);
    0x0051_cfd0 "CServerExoApp::GetMoveToPausedTimeOfDay" ret 0 Field(0x1_00ac);
    0x0051_cff0 "CServerExoApp::" ret 0x1c Call(0x0053_cc80);
    0x0051_d030 "CServerExoApp::" ret 0x1c Call(0x0053_ccf0);
    0x0051_d070 "CServerExoApp::" ret 4 Call(0x0053_cf10);
    0x0051_d090 "CServerExoApp::ExecuteLoadModule" ret 4 Call(0x0053_0170);
    0x0051_d0b0 "CServerExoApp::" ret 4 SetString(0x1_f348);
    0x0051_d0e0 "CServerExoApp::" ret 0 Call(0x0053_aed0);
    0x0051_d100 "CServerAIList::CServerAIList" ret 0 Custom => ai_list_construct;
    0x0051_d130 "CServerAIList::~CServerAIList" ret 0 Custom => ai_list_destruct;
    0x0051_d150 "CServerAIList::AddObject" ret 4 Custom => ai_list_add;
}

/// The internal object as the forwarders use it.
pub trait Internal {
    /// The internal's dword at `offset`.
    fn dword(&mut self, offset: u32) -> u32;
    /// Its word at `offset`.
    fn word(&mut self, offset: u32) -> u16;
    /// Writes its dword at `offset`.
    fn set_dword(&mut self, offset: u32, value: u32);
    /// The address of its member at `offset`.
    fn member(&mut self, offset: u32) -> u32;
    /// Calls the game's function `target` on it with `args`.
    fn call(&mut self, target: u32, args: &[u32]) -> u32;
    /// `CExoString::operator=` on its string at `offset`, from the CExoString at `from`.
    fn assign_string(&mut self, offset: u32, from: u32);
    /// `CExoString::CExoString(const CExoString &)` of its string at `offset` into `into`.
    fn copy_string(&mut self, offset: u32, into: u32);
}

/// The forwarder at `address`.
pub fn find(address: u32) -> Option<&'static Forwarder> {
    FORWARDERS.iter().find(|f| f.address == address)
}

/// A forwarder run over the internal object with the arguments it was called with (as many as
/// its pops). None for a `Kind::standalone` row (its own function below) or the wrong number
/// of arguments.
pub fn forward<I: Internal + ?Sized>(f: &Forwarder, internal: &mut I, args: &[u32]) -> Option<u32> {
    if args.len() != f.pops as usize / 4 {
        return None;
    }
    Some(match f.kind {
        Kind::Field(at) => internal.dword(at),
        Kind::Half(at) => internal.word(at) as u32,
        Kind::Store(at) => {
            internal.set_dword(at, args[0]);
            args[0]
        }
        Kind::Member(at) => internal.member(at),
        Kind::Call(target) => internal.call(target, args),
        Kind::CallOut(target) => {
            internal.call(target, args);
            args[0]
        }
        Kind::SetString(at) => {
            internal.assign_string(at, args[0]);
            internal.member(at)
        }
        Kind::GetString(at) => {
            internal.copy_string(at, args[0]);
            args[0]
        }
        Kind::Custom => return None,
    })
}

/// The handles the standalone members pass around: the game's pointers (0 for none), or whatever
/// non-zero number an implementation keys its objects by.
pub type Handle = u32;

/// What the standalone members of CServerExoApp call, in the game's terms.
pub trait App {
    /// `allocator(size)`; 0 when it fails.
    fn operator_new(&mut self, size: u32) -> Handle;
    /// `allocator`.
    fn operator_delete(&mut self, block: Handle);
    /// CServerExoAppInternal::CServerExoAppInternal on a block (internal.rs `construct`).
    fn construct_internal(&mut self, block: Handle) -> Handle;
    /// CServerExoAppInternal::~CServerExoAppInternal.
    fn destruct_internal(&mut self, internal: Handle);
    fn set_vtable(&mut self, vtable: u32);
    /// `this + 4` written.
    fn set_internal(&mut self, internal: Handle);
    /// `this + 4` read.
    fn internal(&mut self) -> Handle;
    /// CServerExoAppInternal::GetModule.
    fn module(&mut self) -> Handle;
    /// CSWSModule::GetArea.
    fn module_area(&mut self, module: Handle) -> Handle;
    /// CServerExoApp::ClientToServerObjectId.
    fn client_to_server_object_id(&mut self, id: u32) -> u32;
    /// CServerExoApp::GetCreatureByGameObjectID.
    fn creature_by_id(&mut self, id: u32) -> Handle;
    /// The creature's CPathfindInformation pointer.
    fn creature_pathfind(&mut self, creature: Handle) -> u32;
    /// The area's (the CPathfindInformation its TestDirectLine uses) written.
    fn set_area_pathfind(&mut self, area: Handle, pathfind: u32);
    fn area_test_direct_line(&mut self, area: Handle, args: [u32; 6]) -> u32;
    /// CClientExoApp::GetMiniGame (the client app from CAppManager +4) answering non-zero.
    fn client_minigame(&mut self) -> bool;
    fn area_compute_height(&mut self, area: Handle, position: u32, room: u32) -> u32;
    /// CServerExoAppInternal::UpDatePlayerPosition(id, position*, facing*).
    fn internal_update_player_position(&mut self, id: u32, position: u32, facing: u32);
    /// CServerExoAppInternal::IsInjured(id).
    fn internal_is_injured(&mut self, id: u32) -> u32;
    /// CSWSObject::ClearAllActions(1).
    fn clear_actions(&mut self, creature: Handle);
    /// CSWSCombatRound::RemoveAllActions on the creature's combat round.
    fn combat_round_remove_all_actions(&mut self, creature: Handle);
    /// The creature's combat round's written.
    fn set_combat_round_b20(&mut self, creature: Handle, value: u32);
    /// on the creature (its attack target).
    fn set_attack_target(&mut self, creature: Handle, id: u32);
    /// The creature's dword at `offset` written.
    fn set_creature_dword(&mut self, creature: Handle, offset: u32, value: u32);
    /// on the area (the room under a point: walkmesh::room_index).
    fn area_room_at(&mut self, area: Handle, a: u32, b: u32) -> u32;
    /// CGameObjectArray::GetGameObject(id, &out) on the internal's object array
    /// the object, or what `out` held before (0).
    fn object_array_get(&mut self, id: u32) -> Handle;
}

/// CBaseExoApp's dispatch table and CServerExoApp's (the constructor writes both, in that order).
pub const BASE_VTABLE: u32 = 0x0099_23c4;
pub const VTABLE: u32 = 0x0099_2398;
/// sizeof(CServerExoAppInternal): what CServerExoApp's constructor news.
pub const INTERNAL_SIZE: u32 = 0x1_f350;
/// The frame rate GetFPS answers.
pub const FPS: f32 = 100.0;

/// CServerExoApp::CServerExoApp: the two vtables, then `allocator(0x1f350)` and
/// the internal's constructor on it (0 when the allocation failed) into +4.
pub fn construct<A: App + ?Sized>(a: &mut A) {
    a.set_vtable(BASE_VTABLE);
    a.set_vtable(VTABLE);
    let block = a.operator_new(INTERNAL_SIZE);
    let internal = if block == 0 { 0 } else { a.construct_internal(block) };
    a.set_internal(internal);
}

/// CServerExoApp::GetFPS: 100.0 in return value.
pub fn fps() -> f32 {
    FPS
}

/// CServerExoApp::~CServerExoApp: its dispatch table, then the internal destroyed and
/// deleted when there is one.
pub fn destruct<A: App + ?Sized>(a: &mut A) {
    a.set_vtable(VTABLE);
    let internal = a.internal();
    if internal != 0 {
        a.destruct_internal(internal);
        a.operator_delete(internal);
    }
}

/// CServerExoApp::GetModuleDescription: the module's (its description), 0
/// without a module. GetModule is called twice.
pub fn module_description<A: App + ?Sized>(a: &mut A) -> u32 {
    if a.module() == 0 {
        return 0;
    }
    a.module().wrapping_add(0x4c)
}

pub fn game_object<A: App + ?Sized>(a: &mut A, id: u32) -> Handle {
    a.object_array_get(id)
}

/// CServerExoApp::IsInjured: the client's id made the server's, then the internal's
/// IsInjured.
pub fn is_injured<A: App + ?Sized>(a: &mut A, client_id: u32) -> u32 {
    let id = a.client_to_server_object_id(client_id);
    a.internal_is_injured(id)
}

/// What TestDirectLine found in place of the module's area when there is no module: the local
/// it reads is never written on that path, so it holds whatever the stack held (the caller's
/// leftovers). The lift answers 0 there rather than guess.
pub const NO_MODULE_AREA: Handle = 0;

pub fn test_direct_line<A: App + ?Sized>(a: &mut A, args: [u32; 8]) -> u32 {
    let area = if a.module() != 0 {
        let module = a.module();
        a.module_area(module)
    } else {
        NO_MODULE_AREA
    };
    let id = a.client_to_server_object_id(args[0]);
    let creature = a.creature_by_id(id);
    let rest = [args[2], args[3], args[4], args[5], args[6], args[7]];
    if creature != 0 && area != 0 {
        let pathfind = a.creature_pathfind(creature);
        a.set_area_pathfind(area, pathfind);
        return a.area_test_direct_line(area, rest);
    }
    if area != 0 && a.client_minigame() {
        return a.area_test_direct_line(area, rest);
    }
    0
}

pub fn creature_pathfind_information<A: App + ?Sized>(a: &mut A, client_id: u32) -> u32 {
    let id = a.client_to_server_object_id(client_id);
    let creature = a.creature_by_id(id);
    if creature == 0 { 0 } else { a.creature_pathfind(creature) }
}

pub fn compute_height<A: App + ?Sized>(a: &mut A, _unused: u32, position: u32, room: u32) -> u32 {
    if a.module() == 0 {
        return 0;
    }
    let module = a.module();
    let area = a.module_area(module);
    if area == 0 {
        return 0;
    }
    a.area_compute_height(area, position, room)
}

pub fn update_player_position<A: App + ?Sized>(a: &mut A, client_id: u32, position: u32, facing: u32) {
    let id = a.client_to_server_object_id(client_id);
    a.internal_update_player_position(id, position, facing);
}

pub fn clear_all_actions<A: App + ?Sized>(a: &mut A, id: u32) {
    let creature = a.creature_by_id(id);
    if creature == 0 {
        return;
    }
    a.clear_actions(creature);
    a.combat_round_remove_all_actions(creature);
    a.set_combat_round_b20(creature, INVALID);
    a.set_attack_target(creature, INVALID);
    a.set_creature_dword(creature, 0x548, INVALID);
    a.set_creature_dword(creature, 0x568, INVALID);
    a.set_creature_dword(creature, 0x56c, INVALID);
}

/// : the creature's (the id as given) combat round's actions removed.
pub fn remove_combat_actions<A: App + ?Sized>(a: &mut A, id: u32) {
    let creature = a.creature_by_id(id);
    if creature != 0 {
        a.combat_round_remove_all_actions(creature);
    }
}

pub fn room_at<A: App + ?Sized>(a: &mut A, _unused: u32, b: u32, c: u32) -> u32 {
    if a.module() == 0 {
        return u32::MAX;
    }
    let module = a.module();
    let area = a.module_area(module);
    if area == 0 {
        return u32::MAX;
    }
    a.area_room_at(area, b, c)
}

/// CServerAIList (CServerAIMaster's per-level object lists): a CExoArrayList<unsigned long> and
/// the dword after it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AiList {
    pub ids: Vec<u32>,
    /// (the round-robin position UpdateState keeps).
    pub at_0c: u32,
}

pub fn ai_list_construct() -> AiList {
    AiList { ids: Vec::new(), at_0c: 0 }
}

/// (only the unwind funclets call it): the array freed.
pub fn ai_list_destruct(list: &mut AiList) {
    list.ids = Vec::new();
}

/// (CServerAIMaster::AddObject's call): CExoArrayList<unsigned long>::AddUnique
/// then 1.
pub fn ai_list_add(list: &mut AiList, id: u32) -> u32 {
    if !list.ids.contains(&id) {
        list.ids.push(id);
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_in_address_order_and_has_no_gaps_it_knows_of() {
        for w in FORWARDERS.windows(2) {
            assert!(w[0].address < w[1].address, "{:#x}", w[1].address);
        }
        assert_eq!(FORWARDERS.len(), 123);
        assert!(FORWARDERS.iter().all(|f| (0x0051_bc20..0x0051_d170).contains(&f.address)));
        for f in FORWARDERS {
            assert_eq!(f.kind == Kind::Custom, !f.handler.is_empty(), "{}", f.name);
        }
    }


    /// A recording internal object.
    #[derive(Default)]
    struct Fake {
        fields: std::collections::BTreeMap<u32, u32>,
        log: Vec<String>,
    }

    impl Internal for Fake {
        fn dword(&mut self, offset: u32) -> u32 {
            self.fields.get(&offset).copied().unwrap_or(0)
        }
        fn word(&mut self, offset: u32) -> u16 {
            self.dword(offset) as u16
        }
        fn set_dword(&mut self, offset: u32, value: u32) {
            self.fields.insert(offset, value);
        }
        fn member(&mut self, offset: u32) -> u32 {
            0x1000_0000 + offset
        }
        fn call(&mut self, target: u32, args: &[u32]) -> u32 {
            self.log.push(format!("call {args:x?}"));
            target ^ 1
        }
        fn assign_string(&mut self, _offset: u32, from: u32) {
            self.log.push(format!("assign from {from:#x}"));
        }
        fn copy_string(&mut self, _offset: u32, into: u32) {
            self.log.push(format!("copy into {into:#x}"));
        }
    }

    #[test]
    fn forward_runs_a_row() {
        let mut f = Fake::default();
        f.fields.insert(0x1_0008, 0x0001_0002);
        assert_eq!(forward(find(0x0051_c320).unwrap(), &mut f, &[]), Some(2));
        assert_eq!(forward(find(0x0051_cf50).unwrap(), &mut f, &[7]), Some(7));
        assert_eq!(f.fields[&0x1_00b0], 7);
        assert_eq!(forward(find(0x0051_c8d0).unwrap(), &mut f, &[]), Some(0x1001_f0b4));
        assert_eq!(forward(find(0x0051_c690).unwrap(), &mut f, &[1, 2]), Some(0x0053_8321));
        assert_eq!(forward(find(0x0051_c560).unwrap(), &mut f, &[0x40]), Some(0x40));
        assert_eq!(forward(find(0x0051_c560).unwrap(), &mut f, &[]), None);
        assert_eq!(forward(find(0x0051_bfd0).unwrap(), &mut f, &[0x50]), Some(0x50));
        assert_eq!(forward(find(0x0051_c910).unwrap(), &mut f, &[0; 8]), None);
        assert_eq!(f.log, ["call [1, 2]", "call [40]", "copy into 0x50"]);
    }

    #[test]
    fn the_ai_list_adds_each_id_once() {
        let mut l = ai_list_construct();
        assert_eq!(ai_list_add(&mut l, 5), 1);
        assert_eq!(ai_list_add(&mut l, 5), 1);
        assert_eq!(ai_list_add(&mut l, 6), 1);
        assert_eq!(l.ids, [5, 6]);
        ai_list_destruct(&mut l);
        assert!(l.ids.is_empty());
    }
}
