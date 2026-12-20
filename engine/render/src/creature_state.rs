use crate::aur_math;
use crate::creature_combat::{Bits3, Mem, peek_u8, peek_u16, peek3};
use crate::creature_equip::{self as eq, INVALID};

/// g_pAppManager: +4 the client app, +8 the server app.
pub const APP_MANAGER: u32 = 0x00a1_b4a4;
pub const RULES: u32 = 0x00a1_b4d0;
/// The global LookAt's lock and the creature's own: ResetCameraToFollow's camera-mode-5 flag.
pub const STICK_FLAG: u32 = 0x00a1_06dc;
/// SetPosition's debug switch.
pub const CORNERS_SWITCH: u32 = 0x00a7_fe98;
pub const FOUND_BYTE: u32 = 0x0099_447f;
/// appearance.2da's PERSPACE and CREPERSPACE column indices (CTwoDimArrays::Load2DArrays).
pub const PERSPACE: u32 = 0x00a0_fde8;
pub const CREPERSPACE: u32 = 0x00a0_fda0;
/// CClientAIMaster::UpdateState's timers: the frame's start (a 64-bit high resolution time), the end, and the two
/// durations in ms (floats).
pub const AI_START: u32 = 0x00a7_f000;
pub const AI_END: u32 = 0x00a7_eff8;
pub const AI_OBJECTS_MS: u32 = 0x00a7_f00c;
pub const AI_MODULE_MS: u32 = 0x00a7_f008;
/// g_pExoBase (+4 its CExoTimers).
pub const EXO_BASE: u32 = 0x00a1_b488;

/// The in-game GUI's panel queries ReAttachCamera and ResetCameraToFollow make.
pub const PANEL_CONVERSATION: u32 = 0x106d;
pub const PANEL_CUTSCENE: u32 = 0x106e;
pub const PANEL_STICK: u32 = 0x106a;

/// The client app (g_pAppManager +4).
pub fn client_app<H: Mem + ?Sized>(h: &H) -> u32 {
    h.peek(h.global(APP_MANAGER), 4)
}

/// The server app (g_pAppManager +8; 0 on a client without one).
pub fn server_app<H: Mem + ?Sized>(h: &H) -> u32 {
    h.peek(h.global(APP_MANAGER), 8)
}

/// The calls these functions make out of themselves. `object` arguments are addresses.
#[allow(clippy::too_many_arguments)]
pub trait StateHost: Mem {
    // --- the client app (g_pAppManager +4)
    /// CClientExoApp::GetItemByGameObjectID.
    fn item_by_id(&mut self, id: u32) -> u32;
    /// : the client object an id names, 0 for none.
    fn game_object(&mut self, id: u32) -> u32;
    /// CClientExoApp::GetPlayerCreature.
    fn player_creature(&mut self) -> u32;
    /// CClientExoApp::GetPlayerCreatureId.
    fn player_creature_id(&mut self) -> u32;
    /// CClientExoApp::GetModule.
    fn module(&mut self) -> u32;
    /// CClientExoApp::GetSWParty.
    fn party(&mut self) -> u32;
    /// CSWParty::GetIndex (`(id)`): the creature's place in the party.
    fn party_index(&mut self, party: u32, id: u32) -> u32;
    /// CClientExoApp::GetClientOptions.
    fn client_options(&mut self) -> u32;
    /// CClientExoApp::SetInputClass (`(class, flag)`).
    fn set_input_class(&mut self, class: u32, flag: u32);
    /// CClientExoApp::SetCombatMode (`(mode)`).
    fn app_set_combat_mode(&mut self, mode: u32);
    /// GetGameObjectArray.
    fn game_object_array(&mut self) -> u32;
    /// CGameObjectArray::GetGameObject (`(id, &out)`): its byte answer and what it wrote to `out`.
    fn get_game_object(&mut self, array: u32, id: u32) -> (u8, u32);

    // --- the server app (g_pAppManager +8)
    /// CServerExoApp::ClientToServerObjectId.
    fn client_to_server_id(&mut self, server_app: u32, id: u32) -> u32;
    /// CServerExoApp::GetCreatureByGameObjectID.
    fn server_creature_by_id(&mut self, server_app: u32, id: u32) -> u32;
    /// CServerExoApp::ComputeHeight (`(area, &position, 1)`, its x87 result stored as a float).
    fn compute_height(&mut self, server_app: u32, area: u32, position: u32, flag: u32) -> f32;

    // --- the creature and its server object
    /// CSWCObject::GetServerObject (0x7f2540).
    fn server_object(&mut self) -> u32;
    /// The server object's dispatch table (AsSWSCreature).
    fn as_server_creature(&mut self, object: u32) -> u32;
    /// The server creature's dispatch table (dead).
    fn server_dead(&mut self, creature: u32) -> u32;
    /// The server creature's dispatch table `(0)`: its hit points (a short).
    fn server_hit_points(&mut self, creature: u32) -> i16;
    /// The creature's own dispatch table (AsSWCCreature).
    fn as_creature(&mut self) -> u32;
    fn own_0x88(&mut self, arg: u32);
    /// The creature's own dispatch table (the position changed).
    fn own_0x90(&mut self);
    /// A client object's dispatch table (the creature it is, for the PERSPACE readers).
    fn object_0x70(&mut self, object: u32) -> u32;
    /// A client object's dispatch table (AsSWCItem).
    fn as_item(&mut self, object: u32) -> u32;
    /// CSWCItem::PowerItem (0x7fe6c0, `(on, 0, 1, 0)`).
    fn power_item(&mut self, item: u32, on: u32, a: u32, b: u32, c: u32);
    fn item_model_shadows(&mut self, model: u32, slot: u32);
    fn anim_base_shadows(&mut self, base: u32, slot: u32);
    /// The anim base's dispatch table `(&position)`.
    fn anim_base_set_position(&mut self, base: u32, position: u32);
    fn object_0x20_position(&mut self, object: u32, position: u32) -> u32;
    /// CSWCAnimBase::Hilite (`(a, b, d)`).
    fn anim_base_hilite(&mut self, base: u32, a: u32, b: u8, d: u32) -> u32;
    /// CSWCAnimBase::UnHilite (`(b)`).
    fn anim_base_unhilite(&mut self, base: u32, b: u8) -> u32;
    /// CExoString::CExoString(const CExoString &) on `out`.
    fn exo_copy(&mut self, out: u32, from: u32);
    /// CSWCCreature::ComputeWeaponOverlays (`(mode, unused)`).
    fn compute_weapon_overlays(&mut self, mode: u32, b: u32);
    /// CSWCCreature::LookAt (`(target, seconds)`).
    fn look_at(&mut self, target: u32, seconds: f32);

    // --- LookAt
    /// The creature's own dispatch table `(part, flag)`: its model part (0xfe the head, 0xff the body).
    fn own_model(&mut self, part: u32, flag: u32) -> u32;
    /// A client object's dispatch table `(part, flag)`.
    fn object_model(&mut self, object: u32, part: u32, flag: u32) -> u32;
    /// A client object's dispatch table (the object LookAt turns toward).
    fn as_object(&mut self, object: u32) -> u32;
    /// C2DA::GetINTEntry (`(row, column, &out)`): its answer and what it wrote (read only when it answers).
    fn int_entry(&mut self, table: u32, row: u32, column: u32) -> (u32, i32);
    /// C2DA::GetCExoStringEntry (`(row, column, &out)`): its answer and the text it left in the string.
    fn string_entry(&mut self, table: u32, row: u32, column: u32) -> (u32, String);
    /// A Gob's dispatch table : its name.
    fn gob_name(&mut self, gob: u32) -> String;
    /// CSWCCreature::GetHeadTurnHorizontal.
    fn head_turn_horizontal(&mut self) -> f32;
    /// CSWCCreature::GetHeadTurnVertical.
    fn head_turn_vertical(&mut self) -> f32;
    /// A Gob's dispatch table `(target model, node, bone, horizontal, vertical, 0.25, seconds)`: the look at.
    fn gob_look_at(&mut self, gob: u32, target: u32, node: &str, bone: &str, horizontal: f32, vertical: f32, speed: f32, seconds: f32);
    /// A Gob's dispatch table : the look let go.
    fn gob_stop_look(&mut self, gob: u32);

    // --- LipSync
    /// CExoIni::CExoIni, `(&out, file, section, key)` and ~CExoIni: the ini's
    /// answer and the text it left in `out` (None for a null text).
    fn ini_string(&mut self, file: &str, section: &str, key: &str) -> (u32, Option<String>);
    /// allocator(0x30) and CLIP::CLIP: the lip file's object, 0 when the allocation failed.
    fn clip_create(&mut self) -> u32;
    /// CLIP::LoadLip.
    fn clip_load(&mut self, clip: u32, name: &str) -> u32;
    fn clip_count(&mut self, clip: u32) -> u32;
    fn clip_length(&mut self, clip: u32) -> f32;
    /// `(i)` (x87): key `i`'s time (0.0 past the count).
    fn clip_time(&mut self, clip: u32, i: u32) -> f32;
    /// `(i)`: key `i`'s shape (a byte; 0 past the count).
    fn clip_shape(&mut self, clip: u32, i: u32) -> u32;
    fn clip_unload(&mut self, clip: u32);
    /// The CLIP's dispatch table +0 `(1)`: its deleting destructor.
    fn clip_delete(&mut self, clip: u32);
    /// : the lip animation stopped.
    fn stop_lip(&mut self);
    /// The anim base's dispatch table `(times, shapes, count, length)`: the lip animation started (it keeps copies: the
    /// arrays are freed when it returns).
    fn anim_base_lip(&mut self, base: u32, times: &[f32], shapes: &[f32], count: u32, length: f32) -> u32;

    // --- the appearance
    /// CSWCCreatureAppearance::GetCameraFollowPart.
    fn appearance_camera_follow_part(&mut self, appearance: u32) -> u32;
    /// CSWCCreatureAppearance::GetFollowingBody.
    fn appearance_following_body(&mut self, appearance: u32) -> u32;
    /// CSWCCreatureAppearance::GetHeadHeightOffset.
    fn appearance_head_height_offset(&mut self, appearance: u32) -> f32;
    /// (CameraHeightOffset, x87).
    fn appearance_camera_height_offset(&mut self, appearance: u32) -> f32;
    /// C2DA::GetFLOATEntry (`(row, column, &out)`): what it wrote (the caller's 0.0 when nothing).
    fn float_entry(&mut self, table: u32, row: u32, column: u32, out: f32) -> f32;

    // --- the module and the camera (the standalone's follow camera answers)
    fn gui_panel(&mut self, gui: u32, panel: u32) -> u32;
    /// CSWCModule::SetCameraFollow (0x7f3770, `(id, part)`).
    fn set_camera_follow(&mut self, module: u32, id: u32, part: u32);
    /// CSWCModule::RestoreCamera (0x7f7220).
    fn restore_camera(&mut self, module: u32);
    /// on the stick panel (the stick camera's target let go).
    fn clear_stick_target(&mut self, panel: u32);
    /// CSWCModule::Update (0x7f3640, `(seconds)`).
    fn module_update(&mut self, module: u32, seconds: f32);

    // --- CClientAIMaster
    /// CClientAIList::GetNextObject on the master's +4.
    fn ai_next(&mut self, list: u32) -> u32;
    /// An AI object's dispatch table (its AIUpdate).
    fn ai_update(&mut self, object: u32);
    /// CExoTimers::GetHighResolutionTimer on g_pExoBase +4.
    fn high_resolution_timer(&mut self, timers: u32) -> u64;
    fn snapshot_time_difference(&mut self, timer: u32) -> i64;
    /// Writes the engine global at `address`.
    fn set_global(&mut self, address: u32, value: u32);
}

// ---------------------------------------------------------------------------------------------------------------
// The accessors

pub fn get_name<H: StateHost + ?Sized>(h: &mut H, out: u32) -> u32 {
    let stats = h.peek(h.this(), 0x310);
    h.exo_copy(out, stats.wrapping_add(0x14));
    out
}

pub fn is_hostile<H: Mem + ?Sized>(h: &H) -> u32 {
    u32::from(peek_u8(h, h.this(), 0x2f4) == 2)
}

pub fn reset_update_times<H: Mem + ?Sized>(h: &mut H, a: u32, b: u32) {
    let this = h.this();
    h.poke(this, 0x3c, a);
    h.poke(this, 0x40, b);
}

pub fn set_engaged_state<H: Mem + ?Sized>(h: &mut H, state: u32) {
    let this = h.this();
    h.poke(this, 0x13c, state);
}

/// CSWCCreature::GetServerCreature: GetServerObject twice, its AsSWSCreature, 0
/// without a server object. Co-op dispatched it: its contract (the server object's creature or 0) stays.
pub fn get_server_creature<H: StateHost + ?Sized>(h: &mut H) -> u32 {
    if h.server_object() == 0 {
        return 0;
    }
    let object = h.server_object();
    h.as_server_creature(object)
}

pub fn hilite<H: StateHost + ?Sized>(h: &mut H, a: u32, b: u8, _c: u32, d: u32) -> u32 {
    let base = h.peek(h.this(), 0x68);
    if base == 0 { 0 } else { h.anim_base_hilite(base, a, b, d) }
}

pub fn unhilite<H: StateHost + ?Sized>(h: &mut H, b: u8) -> u32 {
    let base = h.peek(h.this(), 0x68);
    if base == 0 { 0 } else { h.anim_base_unhilite(base, b) }
}

pub fn get_camera_follow_part<H: StateHost + ?Sized>(h: &mut H) -> u32 {
    let appearance = h.peek(h.this(), 0x224);
    h.appearance_camera_follow_part(appearance)
}

/// CSWCCreature::GetFollowingBody: the appearance's.
pub fn get_following_body<H: StateHost + ?Sized>(h: &mut H) -> u32 {
    let appearance = h.peek(h.this(), 0x224);
    h.appearance_following_body(appearance)
}

/// CSWCCreature::GetHeadHeightOffset: the appearance's.
pub fn get_head_height_offset<H: StateHost + ?Sized>(h: &mut H) -> f32 {
    let appearance = h.peek(h.this(), 0x224);
    h.appearance_head_height_offset(appearance)
}

pub fn camera_height_offset<H: StateHost + ?Sized>(h: &mut H) -> f32 {
    let appearance = h.peek(h.this(), 0x224);
    h.appearance_camera_height_offset(appearance)
}

pub fn compute_z_value<H: StateHost + ?Sized>(h: &mut H, area: u32, position: u32) {
    let server = server_app(h);
    if server == 0 {
        return;
    }
    h.poke(position, 8, 0.0f32.to_bits());
    let server = server_app(h);
    let z = h.compute_height(server, area.wrapping_add(0x110), position, 1);
    h.poke(position, 8, z.to_bits());
}

pub fn set_look_lock<H: StateHost + ?Sized>(h: &mut H, on: u32) {
    let this = h.this();
    if on != 0 {
        h.look_at(INVALID, 0.0);
        h.poke(this, 0x140, 1);
    } else {
        h.poke(this, 0x140, 0);
    }
}

/// The CExoString global LookAt takes the head's bone from when it is not empty.
pub const HEAD_BONE_OVERRIDE: u32 = 0x00a7_eb24;
/// appearance.2da's HEADBONE and HEADTRACK column indices.
pub const HEADBONE: u32 = 0x00a0_fdcc;
pub const HEADTRACK: u32 = 0x00a0_fdd0;
/// The bone LookAt turns without a HEADBONE cell.
pub const DEFAULT_HEAD_BONE: &str = "hturn_g";
/// The node it looks at on a creature (object type 5).
pub const CREATURE_LOOK_NODE: &str = "CAMERAHOOK";
/// The rate LookAt hands the Gobs.
pub const LOOK_SPEED: f32 = 0.25;

fn appearance_table<H: Mem + ?Sized>(h: &H) -> u32 {
    h.peek(h.peek(h.global(RULES), 0x130), 0x10)
}

pub fn look_at<H: StateHost + ?Sized>(h: &mut H, target: u32, seconds: f32) -> u32 {
    let this = h.this();
    if h.peek(this, 0x140) != 0 || h.peek(this, 0x3fc) == target || h.peek(this, 0x54) != 0 || h.peek(this, 0x224) == 0 {
        return 0;
    }
    let head = h.own_model(0xfe, 0);
    let body = h.own_model(0xff, 0);
    if head == 0 && body == 0 {
        return 0;
    }
    let row = u32::from(peek_u16(h, h.peek(this, 0x224), 0x18));
    let table = appearance_table(h);
    let (found, value) = h.int_entry(table, row, h.global(HEADTRACK));
    let track = if found == 0 { 0 } else { value };
    if track == 0 || target == INVALID {
        h.poke(this, 0x3fc, INVALID);
        if head != 0 {
            h.gob_stop_look(head);
        }
        if body != 0 {
            h.gob_stop_look(body);
        }
        return 0;
    }
    let object = h.game_object(target);
    if object == 0 {
        return 0;
    }
    let other = h.as_object(object);
    if other == 0 || h.object_model(other, 0xff, 0) == 0 {
        return 0;
    }
    let there = bits(peek3(h, other, 0x24));
    let here = bits(peek3(h, this, 0x24));
    let d = [sub(there[0], here[0]), sub(there[1], here[1]), sub(there[2], here[2])];
    let w = |x: f32| f64::from(x);
    let distance = ((w(d[0]) * w(d[0]) + w(d[1]) * w(d[1])) + w(d[2]) * w(d[2])) as f32;
    let reach = (w(seconds) * w(seconds)) as f32;
    if reach < distance {
        return 0;
    }
    let bone = match h.exo_text(HEAD_BONE_OVERRIDE) {
        text if !text.is_empty() => text,
        _ => {
            let row = u32::from(peek_u16(h, h.peek(this, 0x224), 0x18));
            let table = appearance_table(h);
            match h.string_entry(table, row, h.global(HEADBONE)) {
                (0, _) => DEFAULT_HEAD_BONE.to_string(),
                (_, text) => text,
            }
        }
    };
    let horizontal = h.head_turn_horizontal();
    let vertical = h.head_turn_vertical();
    let node = if peek_u8(h, other, 8) == 5 {
        CREATURE_LOOK_NODE.to_string()
    } else {
        let model = h.object_model(other, 0xff, 1);
        h.gob_name(model)
    };
    h.poke(this, 0x3fc, target);
    for gob in [head, body] {
        if gob != 0 {
            let model = h.object_model(other, 0xff, 1);
            h.gob_look_at(gob, model, &node, &bone, horizontal, vertical, LOOK_SPEED, seconds);
        }
    }
    1
}

/// Vector::operator- per part: `fld; fsubr; fstp dword`.
fn sub(a: f32, b: f32) -> f32 {
    (f64::from(a) - f64::from(b)) as f32
}

/// LipSync's once-only ini read: the guard byte and the delay it reads.
pub const LIP_GUARD: u32 = 0x00a7_eb1c;
pub const LIP_DELAY: u32 = 0x00a7_eb20;
/// Where the delay is read: `.\swkotor2.ini`, [Sound Options], Lip Delay.
pub const LIP_INI: (&str, &str, &str) = (".\\swkotor2.ini", "Sound Options", "Lip Delay");
/// The bounds the last key's time must fall between.
const LIP_LAST_LOW: f64 = 0.999_989_986_419_677_7;
const LIP_LAST_HIGH: f64 = 1.000_010_013_580_322_3;

pub fn lip_sync<H: StateHost + ?Sized>(h: &mut H, resref: u32) -> u32 {
    let guard = h.global(LIP_GUARD);
    if guard & 0xff == 0 {
        h.set_global(LIP_GUARD, (guard & !0xff) | 1);
        let (found, text) = h.ini_string(LIP_INI.0, LIP_INI.1, LIP_INI.2);
        if found != 0 {
            let delay = text.map_or(0.0, |t| atof(t.as_bytes()) as f32);
            h.set_global(LIP_DELAY, delay.to_bits());
        }
    }
    let name = resref_text(h, resref);
    let clip = h.clip_create();
    if clip == 0 {
        return 0;
    }
    if h.clip_load(clip, &name) == 0 {
        h.clip_delete(clip);
        return 0;
    }
    let count = h.clip_count(clip);
    let length = h.clip_length(clip);
    let n = count as i32;
    let mut times = Vec::new();
    let mut shapes = Vec::new();
    for i in 0..n.max(0) as u32 {
        times.push((f64::from(h.clip_time(clip, i)) / f64::from(length)) as f32);
        shapes.push(((f64::from(h.clip_shape(clip, i)) + 1.0) / 16.0) as f32);
    }
    let mut result = 0;
    if n > 0 {
        let last = f64::from(times[(n - 1) as usize]);
        // Below 1.00001 and above 0.99999, a NaN passing both (the x87 compares' unordered flags).
        use std::cmp::Ordering::{Greater, Less};
        let below = matches!(last.partial_cmp(&LIP_LAST_HIGH), None | Some(Less));
        let above = matches!(last.partial_cmp(&LIP_LAST_LOW), None | Some(Greater));
        if times[0] == 0.0 && below && above {
            let delay = f32::from_bits(h.global(LIP_DELAY));
            for i in 0..n as u32 {
                let t = h.clip_time(clip, i);
                times[i as usize] = ((f64::from(t) + f64::from(delay)) / f64::from(length)) as f32;
            }
            times[(n - 1) as usize] = 1.0;
            h.stop_lip();
            let base = h.peek(h.this(), 0x68);
            result = h.anim_base_lip(base, &times, &shapes, count, length);
        }
    }
    h.clip_unload(clip);
    h.clip_delete(clip);
    result
}

/// CResRef::GetResRefStr: the sixteen bytes up to the first NUL (the engine copies them to one of four
/// static buffers in turn).
pub fn resref_text<H: Mem + ?Sized>(h: &H, resref: u32) -> String {
    let bytes = h.bytes(resref, 0, 16);
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(16);
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

/// The CRT's atof as LipSync uses it: leading white space, a sign, digits with one point, an exponent
/// the longest such prefix, 0.0 when there is none.
pub fn atof(text: &[u8]) -> f64 {
    let mut i = 0;
    while i < text.len() && matches!(text[i], b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
        i += 1;
    }
    let start = i;
    if i < text.len() && (text[i] == b'+' || text[i] == b'-') {
        i += 1;
    }
    let mut digits = 0;
    while i < text.len() && text[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < text.len() && text[i] == b'.' {
        i += 1;
        while i < text.len() && text[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return 0.0;
    }
    let mantissa_end = i;
    if i < text.len() && (text[i] == b'e' || text[i] == b'E') {
        let mut j = i + 1;
        if j < text.len() && (text[j] == b'+' || text[j] == b'-') {
            j += 1;
        }
        let exponent_start = j;
        while j < text.len() && text[j].is_ascii_digit() {
            j += 1;
        }
        if j > exponent_start {
            i = j;
        }
    }
    let end = i.max(mantissa_end);
    std::str::from_utf8(&text[start..end]).ok().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0)
}

pub fn appearance_space<H: StateHost + ?Sized>(h: &mut H, column_global: u32, object: u32, out: u32) {
    let creature = h.object_0x70(object);
    if creature == 0 {
        return;
    }
    let appearance = h.peek(creature, 0x224);
    let row = u32::from(peek_u16(h, appearance, 0x18));
    let table = appearance_table(h);
    let column = h.global(column_global);
    let v = h.float_entry(table, row, column, 0.0);
    h.poke(out, 0, v.to_bits());
}

// ---------------------------------------------------------------------------------------------------------------
// Shadows, the camera, the combat mode

/// The hands' and the head's slots TurnOnShadows and TurnOffShadows go through, in order.
pub const SHADOW_SLOTS: [u32; 3] = [0x10, 0x20, 0x1];

pub fn set_shadows<H: StateHost + ?Sized>(h: &mut H, on: bool) {
    let this = h.this();
    for slot in SHADOW_SLOTS {
        let id = eq::get_equipped_item_id(&crate::creature_combat::Other(h, this), slot);
        let item = h.item_by_id(id);
        if item != 0 {
            h.item_model_shadows(item.wrapping_add(0x10), if on { 0x110 } else { 0x114 });
        }
    }
    let base = h.peek(this, 0x68);
    if base != 0 {
        h.anim_base_shadows(base, if on { 0xb8 } else { 0xbc });
    }
}

pub fn re_attach_camera<H: StateHost + ?Sized>(h: &mut H) {
    let this = h.this();
    let module = h.module();
    if h.peek(this, 0x328) != 0 {
        return;
    }
    if this != h.player_creature() || h.peek(this, 0x32c) == 0 || module == 0 || h.peek(module, 0x40) == 0 {
        return;
    }
    let gui = h.peek(module, 0x40);
    if h.gui_panel(gui, PANEL_CONVERSATION) != 0 {
        return;
    }
    let gui = h.peek(module, 0x40);
    if h.gui_panel(gui, PANEL_CUTSCENE) != 0 {
        return;
    }
    let (id, part) = (h.peek(this, 4), h.peek(this, 0x330));
    h.set_camera_follow(module, id, part);
    h.poke(this, 0x32c, 0);
    h.poke(this, 0x330, 0);
}

pub fn reset_camera_to_follow<H: StateHost + ?Sized>(h: &mut H) {
    let this = h.this();
    let id = h.peek(this, 4);
    let party = h.party();
    if h.party_index(party, id) != 0 {
        return;
    }
    let options = h.client_options();
    if peek_u8(h, options, 0x75) == 5 {
        h.set_global(STICK_FLAG, 1);
        let module = h.module();
        h.restore_camera(module);
        h.set_input_class(0, 1);
    }
    let module = h.module();
    let gui = h.peek(module, 0x40);
    let panel = h.gui_panel(gui, PANEL_STICK);
    if panel != 0 {
        h.clear_stick_target(panel);
    }
}

pub fn set_lock_orientation_to_object<H: StateHost + ?Sized>(h: &mut H, object: u32, force: u32) {
    let this = h.this();
    if server_app(h) == 0 {
        return;
    }
    let id = h.peek(this, 4);
    let server = server_app(h);
    let server_id = h.client_to_server_id(server, id);
    let server = server_app(h);
    let creature = h.server_creature_by_id(server, server_id);
    if creature == 0 {
        return;
    }
    if force == 0 && down(h, creature) {
        return;
    }
    h.poke(this, 0x30c, object);
}

/// Dead, or a party member at 0 hit points or below.
fn down<H: StateHost + ?Sized>(h: &mut H, creature: u32) -> bool {
    if h.server_dead(creature) != 0 {
        return true;
    }
    h.peek(creature, 0x11ac) != 0 && h.server_hit_points(creature) <= 0
}

pub fn set_combat_mode<H: StateHost + ?Sized>(h: &mut H, mode: u32) {
    let this = h.this();
    let flags = (h.peek(this, 0x458) & !1) | (mode & 1);
    h.poke(this, 0x458, flags);
    if h.peek(this, 4) == h.player_creature_id() {
        let bit = h.peek(this, 0x458) & 1;
        h.app_set_combat_mode(bit);
    }
}

pub fn set_combat_state<H: StateHost + ?Sized>(h: &mut H, state: u32) {
    let this = h.this();
    let old = h.peek(this, 0x138);
    h.poke(this, 0x138, state);
    if state != 0 {
        h.compute_weapon_overlays(0, 1);
    }
    if old != state {
        let creature = get_server_creature(h);
        if creature != 0 && !down(h, creature) {
            for slot in [0x10, 0x20] {
                let id = eq::get_equipped_item_id(&crate::creature_combat::Other(h, this), slot);
                if id == INVALID {
                    continue;
                }
                let object = h.game_object(id);
                if object == 0 || h.as_item(object) == 0 {
                    continue;
                }
                let item = h.as_item(object);
                h.power_item(item, state, 0, 1, 0);
            }
        }
    }
    set_look_lock(h, state);
}

// ---------------------------------------------------------------------------------------------------------------
// The position

pub fn set_position<H: StateHost + ?Sized>(h: &mut H, position: u32) {
    let this = h.this();
    let p = peek3(h, position, 0);
    h.poke(this, 0x24, p[0]);
    h.poke(this, 0x28, p[1]);
    h.poke(this, 0x2c, p[2]);
    let object = h.peek(this, 0x20);
    if object != 0 {
        h.object_0x20_position(object, position);
    }
    if h.global(CORNERS_SWITCH) != 0 {
        h.as_creature();
    }
    let base = h.peek(this, 0x68);
    if base != 0 && h.peek(this, 0x50) == 0 {
        let base = h.peek(this, 0x68);
        h.anim_base_set_position(base, position);
    }
    h.own_0x90();
}

/// The f32 1e-5 compares the square of the distance with (a double).
const NEAR: f64 = 9.999_999_747_378_752e-6;

pub fn face_locked_object<H: StateHost + ?Sized>(h: &mut H) {
    let this = h.this();
    let array = h.game_object_array();
    if array == 0 {
        return;
    }
    let id = h.peek(this, 0x30c);
    let (answer, object) = h.get_game_object(array, id);
    let found = (h.global(FOUND_BYTE & !3) >> ((FOUND_BYTE & 3) * 8)) as u8;
    if answer != found {
        h.own_0x88(this.wrapping_add(0x30));
        return;
    }
    if object == 0 {
        return;
    }
    let there = bits(peek3(h, object, 0x24));
    let here = bits(peek3(h, this, 0x24));
    let mut d = [sub(there[0], here[0]), sub(there[1], here[1]), sub(there[2], here[2])];
    if f64::from(aur_math::dot(d, d)) <= NEAR {
        return;
    }
    d[2] = 0.0;
    let n = crate::combat_fx::normalize(crate::combat_fx::normalize(d));
    h.poke(this, 0x1d8, n[0].to_bits());
    h.poke(this, 0x1dc, n[1].to_bits());
    h.poke(this, 0x1e0, n[2].to_bits());
}

fn bits(v: Bits3) -> [f32; 3] {
    [f32::from_bits(v[0]), f32::from_bits(v[1]), f32::from_bits(v[2])]
}

// ---------------------------------------------------------------------------------------------------------------
// CClientAIMaster

/// The 0.001 (a double) UpdateState's ms are worked out with.
const MS: f64 = 0.001_000_000_047_497_451_3;

pub fn update_state<H: StateHost + ?Sized>(h: &mut H) {
    let this = h.this();
    let list = this.wrapping_add(4);
    let mut object = h.ai_next(list);
    let mut count = h.peek(this, 4) as i32;
    let start = timer(h);
    set_time(h, AI_START, start);
    if object != 0 {
        while count > 0 {
            count -= 1;
            if object != 0 {
                h.ai_update(object);
            }
            object = h.ai_next(list);
        }
    }
    let end = timer(h);
    set_time(h, AI_END, end);
    let objects_ms = (f64::from(end.wrapping_sub(start) as u32 as i32) * MS) as f32;
    h.set_global(AI_OBJECTS_MS, objects_ms.to_bits());
    let start = timer(h);
    set_time(h, AI_START, start);
    let app = client_app(h);
    let world_timer = h.peek(h.peek(app, 4), 0x2c);
    let difference = h.snapshot_time_difference(world_timer);
    let seconds = (difference as f64 / 1_000_000.0) as f32;
    let module = h.module();
    h.module_update(module, seconds);
    let end = timer(h);
    set_time(h, AI_END, end);
    let module_ms = (f64::from(end.wrapping_sub(start) as u32 as i32) * MS) as f32;
    h.set_global(AI_MODULE_MS, module_ms.to_bits());
}

fn timer<H: StateHost + ?Sized>(h: &mut H) -> u64 {
    let timers = h.peek(h.global(EXO_BASE), 4);
    h.high_resolution_timer(timers)
}

fn set_time<H: StateHost + ?Sized>(h: &mut H, at: u32, t: u64) {
    h.set_global(at, t as u32);
    h.set_global(at + 4, (t >> 32) as u32);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atof_takes_the_longest_number() {
        assert_eq!(atof(b"0.25"), 0.25);
        assert_eq!(atof(b"  -1.5e-1x"), -0.15);
        assert_eq!(atof(b"abc"), 0.0);
        assert_eq!(atof(b""), 0.0);
        assert_eq!(atof(b"3e"), 3.0);
        assert_eq!(atof(b".5"), 0.5);
        assert_eq!(atof(b"7."), 7.0);
        assert_eq!(atof(b"0x10"), 0.0);
        assert_eq!(atof(b"+2e+2"), 200.0);
    }

    #[test]
    fn the_lip_bounds_match_expected() {
        assert_eq!(LIP_LAST_LOW, f64::from(0.99999f32));
        assert_eq!(LIP_LAST_HIGH, f64::from(1.00001f32));
    }

    #[test]
    fn the_ms_constant_matches_expected() {
        // (tools/peek.py): 0.001 as a float, widened.
        assert_eq!(MS.to_bits(), f64::from(0.001f32).to_bits());
    }
}
