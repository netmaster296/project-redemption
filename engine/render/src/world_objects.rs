//! The viewer's door, placeable and trigger drivers (door_client.rs, placeable_client.rs, trigger_client.rs
//! object_base.rs) are older cores over the same rules; these lifts are the checked statement of the engine. A host over
//! the viewer's world is not written yet.

/// A virtual call in [`Call::function`]: `VT | the slot's byte offset`, on [`Call::this`].
pub const VT: u32 = 0xf000_0000;

/// the game's globals and functions the standalone flow read and call.
pub mod exe {
    /// g_pAppManager: +4 the client app.
    pub const APP_MANAGER: u32 = 0x00a1_b4a4;
    /// g_pRules: its CTwoDimArrays.
    pub const RULES: u32 = 0x00a1_b4d0;
    pub const RULES_TWO_DAS: u32 = 0x130;
    /// CTwoDimArrays' tables (byte offsets).
    pub const DOORTYPES: u32 = 0x28;
    pub const GENERICDOORS: u32 = 0x2c;
    pub const PLACEABLES: u32 = 0x30;
    pub const CURSORS: u32 = 0x50;
    pub const PLACEABLEOBJSNDS: u32 = 0x74;
    /// The column indices CTwoDimArrays::Load2DArrays caches: doortypes.2da and genericdoors.2da SoundAppType,
    /// placeableobjsnds.2da opened, closed and destroyed.
    pub const COLUMN_DOOR_SOUND_APP: u32 = 0x00a0_ff14;
    pub const COLUMN_GENERIC_SOUND_APP: u32 = 0x00a0_ff18;
    pub const COLUMN_OPENED: u32 = 0x00a0_ff30;
    pub const COLUMN_CLOSED: u32 = 0x00a0_ff34;
    pub const COLUMN_DESTROYED: u32 = 0x00a0_ff38;
    /// The sound system (Play3DOneShotSound's `this`).
    pub const SOUND_MANAGER: u32 = 0x00a1_b494;
    /// The byte CGameObjectArray::Delete's answer is compared with.
    pub const FALSE_BYTE: u32 = 0x0099_447f;
    /// : the quaternion rotation's shortcut for w = ±1 (1 in the game).
    pub const ROTATE_SHORTCUT: u32 = 0x00a0_f190;

    pub const GET_WORLD_TIMER: u32 = 0x0073_f3b0;
    pub const GET_WORLD_TIME: u32 = 0x0051_ad20;
    pub const SUBTRACT_WORLD_TIMES: u32 = 0x0051_af60;
    pub const GET_CLIENT_AI_MASTER: u32 = 0x0073_f790;
    pub const AI_LIST_REMOVE: u32 = 0x007a_21d0;
    pub const GET_GAME_OBJECT_ARRAY: u32 = 0x0073_f4b0;
    pub const OBJECT_ARRAY_DELETE: u32 = 0x0053_ded0;
    pub const GET_IN_GAME_GUI: u32 = 0x0073_f750;
    pub const GET_PLAYER_CREATURE: u32 = 0x0073_f450;
    pub const GET_MODULE_CAMERA: u32 = 0x0073_f490;
    pub const GET_MODULE: u32 = 0x0073_f430;
    pub const GET_SW_GUI_MANAGER: u32 = 0x0073_fea0;
    pub const FADE_OBJECT: u32 = 0x007f_12d0;
    pub const ANIMATION_FIRE_AND_FORGET: u32 = 0x007e_f5d0;
    pub const ANIMATION_LOOPING: u32 = 0x007e_f500;
    pub const GET_TOP_FIRE_FORGET: u32 = 0x007e_fac0;
    pub const REMOVE_TOP_FIRE_FORGET: u32 = 0x007f_00b0;
    pub const GET_LOOPING_ANIMATION: u32 = 0x007e_d980;
    pub const SET_LOOPING_ANIMATION: u32 = 0x007e_d950;
    pub const GET_ANIMATION_LENGTH: u32 = 0x007e_d910;
    pub const INSERT_FIRE_FORGET: u32 = 0x007e_fc40;
    pub const OBJECT_GET_RETICLE_POINT: u32 = 0x007f_26b0;
    /// The CRT's allocator.
    pub const FREE: u32 = 0x0091_96fd;
    pub const GET_INT_AT: u32 = 0x0071_b8b0;
    pub const GET_STRING_AT: u32 = 0x0071_afa0;
    pub const GET_INT_NAMED: u32 = 0x0071_bcf0;
    pub const GET_FLOAT_NAMED: u32 = 0x0071_b670;
    pub const PLAY_3D_ONE_SHOT: u32 = 0x0070_ba90;
    pub const GET_SERVER_DOOR: u32 = 0x0087_be80;
    pub const DOOR_NEXT_STATE: u32 = 0x0061_d7b0;
    pub const GET_SERVER_PLACEABLE: u32 = 0x0084_2d00;
    pub const GET_SERVER_AREA: u32 = 0x007a_ae00;
    pub const NO_NON_WALK_POLYS: u32 = 0x0052_d0e0;
    /// CGuiInGame: (the transition on offer's position) and GetAreaTranstionPosition.
    pub const OFFERED_POSITION: u32 = 0x007c_eaf0;
    pub const SET_TRANSITION_POSITION: u32 = 0x007c_e740;
    /// CExoArrayList<int>: (Add), Count, remove.
    pub const ARRAY_ADD: u32 = 0x0083_ea60;
    pub const ARRAY_COUNT: u32 = 0x0047_6620;
    pub const ARRAY_REMOVE: u32 = 0x0052_e4e0;
    pub const PART_TRIGGER_CREATE: u32 = 0x004e_3eb0;
    pub const PART_TRIGGER_DELETE: u32 = 0x004e_4480;
    pub const PART_TRIGGER_SET_HIGHLIGHT_PARAMS: u32 = 0x004e_4520;
    pub const PART_TRIGGER_SET_HIGHLIGHT: u32 = 0x004e_4500;
    pub const DOOR_ANIMATION_UPDATE: u32 = 0x0087_b3f0;
    pub const DOOR_UPDATE_TRANSITION_DISPLAY: u32 = 0x0087_c9f0;
    pub const PLACEABLE_ANIMATION_UPDATE: u32 = 0x0084_1440;
    pub const TRIGGER_UPDATE_POSITION: u32 = 0x0087_e1d0;
    pub const TRIGGER_UPDATE_TRANSITION_DISPLAY: u32 = 0x0087_f530;
    pub const TRIGGER_ANIMATION_UPDATE: u32 = 0x0087_f410;
    pub const TRIGGER_GET_CENTER: u32 = 0x0087_e410;
    pub const TRIGGER_ADD_TO_RENDER_LIST: u32 = 0x0087_de20;
    /// The CRT's allocator.
    pub const OPERATOR_NEW: u32 = 0x0091_9723;
    pub const OBJECT_CONSTRUCTOR: u32 = 0x007e_d050;
    pub const ANIM_BASE_CONSTRUCTOR: u32 = 0x0085_f7e0;
    pub const ANIM_BASE_DOOR: u32 = 0x008f_8820;
    pub const ANIM_BASE_TRIGGER: u32 = 0x008f_8fe0;
    pub const ANIM_BASE_PLACEABLE: u32 = 0x008f_4090;
    pub const ANIM_BASE_PROJECTILE: u32 = 0x0090_2bb0;
    /// NewCAurObject.
    pub const NEW_AUR_OBJECT: u32 = 0x0046_2320;
    /// The object type bytes the code reads (TRIGGER 7, PROJECTILE 8, PLACEABLE 9, DOOR 10).
    pub const TYPE_TRIGGER: u32 = 0x0099_4476;
    pub const TYPE_PROJECTILE: u32 = 0x0099_4477;
    pub const TYPE_PLACEABLE: u32 = 0x0099_4478;
    pub const TYPE_DOOR: u32 = 0x0099_4479;
    /// The empty string the code hands out ("") and the float 10000.0 the door's animation callback is registered with.
    pub const EMPTY_TEXT: u32 = 0x0098_6925;
    pub const CALLBACK_TIME: u32 = 0x0098_be1c;
    /// MoveNextDoorState's address (the callback).
    pub const MOVE_NEXT_DOOR_STATE: u32 = 0x0087_af40;
    /// The float 1.5 (GetCanSeeHeight's default, LoadModel's head-hit height without the node).
    pub const ONE_AND_A_HALF: u32 = 0x0098_b5c0;
    /// The id of no object.
    pub const INVALID_ID: u32 = 0x7f00_0000;
}

/// One call the standalone code makes: the function (`VT | slot` for a virtual), the object it is called on (0 for a
/// free function), the dwords it is given and, for the one string argument a call has, the text (its slot in `args`
/// holds 0).
#[derive(Clone, Copy, Debug)]
pub struct Call<'a> {
    pub function: u32,
    pub this: u32,
    pub args: &'a [u32],
    pub text: Option<&'a [u8]>,
}

/// What the lifts need from outside the object's block.
pub trait Host {
    fn invoke(&mut self, call: Call<'_>, outs: usize) -> (u32, Vec<u32>);
    /// A call whose answer the engine takes from return value.
    fn invoke_float(&mut self, call: Call<'_>) -> f32;
    fn invoke_string(&mut self, call: Call<'_>) -> (u32, Vec<u8>);
    /// The dword at `at` (an object outside the block, a global).
    fn read(&mut self, at: u32) -> u32;
    /// The text a `char *` points at, up to its NUL (empty for a null pointer).
    fn text(&mut self, at: u32) -> Vec<u8>;
    /// A dword written into an object outside the block (the door's new anim base's, the area of effect's
    /// per-instance arrays).
    fn write(&mut self, at: u32, value: u32);
    /// A word written outside the block (the area of effect's instance states).
    fn write_word(&mut self, at: u32, value: u16);
}

/// Shorthands over [`Host`].
pub trait HostExt: Host {
    fn call(&mut self, function: u32, this: u32, args: &[u32]) -> u32 {
        self.invoke(Call { function, this, args, text: None }, 0).0
    }
    fn call_out(&mut self, function: u32, this: u32, args: &[u32], outs: usize) -> (u32, Vec<u32>) {
        self.invoke(Call { function, this, args, text: None }, outs)
    }
    fn call_text(&mut self, function: u32, this: u32, text: &[u8], args: &[u32]) -> u32 {
        self.invoke(Call { function, this, args, text: Some(text) }, 0).0
    }
    fn call_float(&mut self, function: u32, this: u32, args: &[u32]) -> f32 {
        self.invoke_float(Call { function, this, args, text: None })
    }
    fn read_f32(&mut self, at: u32) -> f32 {
        f32::from_bits(self.read(at))
    }
    fn read_u16(&mut self, at: u32) -> u16 {
        self.read(at) as u16
    }
    fn read_u8(&mut self, at: u32) -> u8 {
        self.read(at) as u8
    }
    fn read_v3(&mut self, at: u32) -> [f32; 3] {
        [self.read_f32(at), self.read_f32(at.wrapping_add(4)), self.read_f32(at.wrapping_add(8))]
    }
    /// The client app (g_pAppManager +4), read as the engine reads it before each of its calls.
    fn app(&mut self) -> u32 {
        let manager = self.read(exe::APP_MANAGER);
        self.read(manager.wrapping_add(4))
    }
    /// GetWorldTimer then GetWorldTime: (day, milliseconds).
    fn world_time(&mut self) -> (u32, u32) {
        let app = self.app();
        let timer = self.call(exe::GET_WORLD_TIMER, app, &[]);
        let (_, t) = self.call_out(exe::GET_WORLD_TIME, timer, &[0, 0], 2);
        (t[0], t[1])
    }
    /// GetWorldTimer then SubtractWorldTimes(later, earlier): (days, milliseconds).
    fn subtract_world_times(&mut self, later: (u32, u32), earlier: (u32, u32)) -> (u32, u32) {
        let app = self.app();
        let timer = self.call(exe::GET_WORLD_TIMER, app, &[]);
        let (_, t) = self.call_out(exe::SUBTRACT_WORLD_TIMES, timer, &[later.0, later.1, earlier.0, earlier.1, 0, 0], 2);
        (t[0], t[1])
    }
    /// One of CTwoDimArrays' tables.
    fn table(&mut self, offset: u32) -> u32 {
        let rules = self.read(exe::RULES);
        let two_das = self.read(rules.wrapping_add(exe::RULES_TWO_DAS));
        self.read(two_das.wrapping_add(offset))
    }
}

impl<H: Host + ?Sized> HostExt for H {}

/// The object's block at the game's offsets, and its address (the `this` of its calls).
pub struct Obj<'a> {
    pub this: u32,
    pub b: &'a mut [u8],
}

impl Obj<'_> {
    pub fn u8(&self, o: usize) -> u8 {
        self.b[o]
    }
    pub fn u16(&self, o: usize) -> u16 {
        u16::from_le_bytes([self.b[o], self.b[o + 1]])
    }
    pub fn u32(&self, o: usize) -> u32 {
        u32::from_le_bytes([self.b[o], self.b[o + 1], self.b[o + 2], self.b[o + 3]])
    }
    pub fn f32(&self, o: usize) -> f32 {
        f32::from_bits(self.u32(o))
    }
    pub fn v3(&self, o: usize) -> [f32; 3] {
        [self.f32(o), self.f32(o + 4), self.f32(o + 8)]
    }
    pub fn set_u8(&mut self, o: usize, v: u8) {
        self.b[o] = v;
    }
    pub fn set_u16(&mut self, o: usize, v: u16) {
        self.b[o..o + 2].copy_from_slice(&v.to_le_bytes());
    }
    pub fn set_u32(&mut self, o: usize, v: u32) {
        self.b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    pub fn set_f32(&mut self, o: usize, v: f32) {
        self.set_u32(o, v.to_bits());
    }
    pub fn set_v3(&mut self, o: usize, v: [f32; 3]) {
        for (k, c) in v.iter().enumerate() {
            self.set_f32(o + 4 * k, *c);
        }
    }
}

/// The dwords an out-parameter call wrote, as floats (0 for any it did not).
pub fn floats<const N: usize>(v: &[u32]) -> [f32; N] {
    std::array::from_fn(|i| f32::from_bits(v.get(i).copied().unwrap_or(0)))
}

/// A float as the x87 holds it.
pub fn w(x: f32) -> f64 {
    f64::from(x)
}

/// A store to a float (`fstp dword`).
pub fn r(x: f64) -> f32 {
    x as f32
}

/// `fistp qword` with the rounding control set to chop (0xc00 ORed into the control word around it, as each of the
/// game's conversions here does): toward zero; a NaN or a value outside the 64-bit range stores the integer
/// indefinite (i64::MIN).
pub fn fistp_chop(x: f64) -> i64 {
    let limit = (1u64 << 63) as f64;
    if x.is_nan() || x >= limit || x < -limit {
        i64::MIN
    } else {
        x.trunc() as i64
    }
}

/// `_stricmp` / `_strnicmp` in the C locale: equal up to `n` bytes (or the NUL) with A-Z folded.
pub fn strnicmp_eq(a: &[u8], b: &[u8], n: usize) -> bool {
    let at = |s: &[u8], i: usize| s.get(i).copied().unwrap_or(0).to_ascii_lowercase();
    for i in 0..n {
        let (x, y) = (at(a, i), at(b, i));
        if x != y {
            return false;
        }
        if x == 0 {
            return true;
        }
    }
    true
}

/// The squared length the engine sums for a difference: `z z + (y y + x x)` in the x87, stored as a float.
pub fn length_squared(d: [f32; 3]) -> f32 {
    r(w(d[2]) * w(d[2]) + (w(d[1]) * w(d[1]) + w(d[0]) * w(d[0])))
}

/// Quaternion::ydir: where the quaternion (w, x, y, z) turns the y axis, each part a float:
/// `(y x - z w) 2`, `1 - (z z + x x) 2`, `(x w + z y) 2`.
pub fn ydir(q: [f32; 4]) -> [f32; 3] {
    let [qw, x, y, z] = q.map(w);
    [r((y * x - z * qw) * 2.0), r(1.0 - (z * z + x * x) * 2.0), r((x * qw + z * y) * 2.0)]
}

/// The x87 compare `fcomp` / `fcompp` of `a` (return value) with `b`: C0 (below), C3 (equal), both and C2 unordered, as the
/// condition codes the engine tests. Below: 0x01; equal: 0x40; unordered: 0x45; above: 0.
pub fn fcom(a: f64, b: f64) -> u8 {
    if a.is_nan() || b.is_nan() {
        0x45
    } else if a < b {
        0x01
    } else if a == b {
        0x40
    } else {
        0
    }
}

/// The parity flag of `test ah, mask` (`jp` taken): an even number of bits set in `ah & mask`.
pub fn parity(codes: u8, mask: u8) -> bool {
    (codes & mask).count_ones().is_multiple_of(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_x87_helpers() {
        assert_eq!(fistp_chop(666.9), 666);
        assert_eq!(fistp_chop(-1.5), -1);
        assert_eq!(fistp_chop(f64::NAN), i64::MIN);
        assert_eq!(fistp_chop(f64::INFINITY), i64::MIN);
        assert_eq!(fistp_chop(1e19) as u32, 0, "the indefinite's low dword");
        assert!(strnicmp_eq(b"DOOR", b"door", 99));
        assert!(!strnicmp_eq(b"doors", b"door", 99));
        assert!(strnicmp_eq(b"OpeningX", b"opening", 7));
        assert!(!strnicmp_eq(b"open", b"opening", 7));
        // jp after `test ah, 0x41`: taken above (0) and unordered (0x41 of 0x45), not below or equal.
        assert!(parity(fcom(2.0, 1.0), 0x41));
        assert!(parity(fcom(f64::NAN, 1.0), 0x41));
        assert!(!parity(fcom(1.0, 2.0), 0x41));
        assert!(!parity(fcom(1.0, 1.0), 0x41));
        assert_eq!(ydir([1.0, 0.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
    }
}
