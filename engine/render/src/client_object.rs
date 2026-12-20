//! CSWCObject, the base of the client's objects (creature, item, placeable, door, trigger, sound object,...): its
//! state at the game's offsets and the base class's functions over an [`ObjectHost`] ( "The client
//! object").
//!
//! standalone: the constructor, the fade machine (GetFinalFadeAlpha, the visual
//! effects' alpha scan, FadeObject, SetDesiredFadeState, SetFadeState), SetArea and
//! SetObjectVisibilityOnSetArea, RemoveShadowBlob, SetGroundNormal, Hilite and UnHilite and the small calls that
//! pass on to the anim base.
//!
//! The x87 steps follow the engine: FadeObject adds or takes `ms / 2000.0` (a double) to or from the f32 alpha and
//! stores an f32; the compares are exact f32 compares with the x87's unordered cases (a NaN alpha counts as "below"
//! when fading in and as "above" when fading out, and is not clamped).

use std::mem::offset_of;

use crate::head_turn::rotation_arc;

/// The object types the visibility rule names.
pub const TYPE_ITEM: u8 = 6;
pub const TYPE_PLACEABLE: u8 = 9;
pub const TYPE_DOOR: u8 = 10;

/// CSWCObject's dispatch table and the id its constructor gives (the second CGameObject argument).
pub const VTABLE: u32 = 0x009a_222c;
pub const INVALID_ID: u32 = 0x7f00_0000;
pub const DEFAULT_A4: f32 = f32::from_bits(0x4006_6666);

/// Slots of the object's own dispatch table the fade functions call (byte offsets): AsCreature, AsPlaceable, ShowShadowBlob
/// the do-nothing base entry beside it, and CSWCCreature's TurnOnShadows / TurnOffShadows.
pub const VF_AS_CREATURE: u32 = 0x2c;
pub const VF_AS_PLACEABLE: u32 = 0x4c;
pub const VF_SHOW_SHADOW_BLOB: u32 = 0x104;
pub const VF_HIDE_SHADOW_BLOB: u32 = 0x108;
pub const VF_SHADOWS_ON: u32 = 0x110;
pub const VF_SHADOWS_OFF: u32 = 0x114;

/// The anim base's dispatch table slots the object passes on to (byte offsets).
pub const AB_ATTACH: u32 = 0x4;
pub const AB_GET_MODEL: u32 = 0x8;
pub const AB_CLOSE: u32 = 0x4;
pub const AB_SLOT_20: u32 = 0x20;
pub const AB_BUMPED_OUT_SHELL: u32 = 0x28;
pub const AB_SET_ALPHA: u32 = 0x94;
pub const AB_SLOT_A0: u32 = 0xa0;
pub const AB_REMOVE_BLOB_A8: u32 = 0xa8;
pub const AB_GROUND_ROTATION: u32 = 0xb4;
pub const AB_REMOVE_BLOB_B8: u32 = 0xb8;

/// The block of CSWCObject (0xfc bytes), at the game's offsets. Names say what the code does with a field; the
/// ones the base class's functions only initialise are kept as words.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClientObject {
    pub vtable: u32,
    /// CGameObject +4.
    pub id: u32,
    /// CGameObject +8: the type byte.
    pub kind: u8,
    pub pad9: [u8; 3],
    pub w0c: [u32; 4],
    pub w1c: u32,
    /// The area (a CSWCArea *).
    pub area: u32,
    pub position: [f32; 3],
    pub orientation: [f32; 3],
    pub gap3c: [u32; 3],
    pub w48: u16,
    pub w4a: u16,
    pub scale: f32,
    pub w50: u32,
    pub w54: u32,
    pub w58: u16,
    /// The fire-and-forget table's length (8).
    pub fire_forget_len: u16,
    /// The fire-and-forget table (`fire_forget_len` entries of 0x1c bytes).
    pub fire_forget: u32,
    pub b60: u8,
    pub pad61: [u8; 3],
    pub w64: u32,
    /// The anim base (a CSWCAnimBase *), 0 without one.
    pub anim_base: u32,
    /// The visual effect list (a CExoLinkedList *).
    pub effects: u32,
    pub array70: [u32; 3],
    pub w7c: u32,
    /// The fade timer's start: the world time (day, milliseconds) SetDesiredFadeState or FadeObject took.
    pub fade_day: u32,
    pub fade_ms: u32,
    /// The timed fade's length and delay in milliseconds.
    pub fade_duration: u32,
    pub fade_delay: u32,
    /// The fade now: 0 out, 1 in, 2 fading in, 3 fading out.
    pub fade_state: u8,
    /// The fade wanted.
    pub fade_desired: u8,
    pub pad92: [u8; 2],
    /// Nonzero: the fade runs on the timer.
    pub fade_timed: u32,
    /// The alpha FadeObject steps.
    pub alpha: f32,
    pub w9c: u32,
    pub wa0: u32,
    pub wa4: f32,
    /// The portrait's CResRef (16 bytes).
    pub portrait: [u8; 16],
    pub portrait_id: u16,
    pub wba: u16,
    pub wbc: u32,
    pub wc0: u32,
    pub wc4: u32,
    pub wc8: u32,
    pub wcc: u32,
    pub wd0: u32,
    /// 1 once SetFadeState or SetDesiredFadeState showed the object, 0 once they hid it (and RemoveShadowBlob's test).
    pub shown: u32,
    /// The ground normal SetGroundNormal keeps.
    pub ground_normal: [f32; 3],
    /// 1: the fade functions leave the object alone.
    pub fade_locked: u32,
    /// The feedback name (a CExoString: text, buffer size).
    pub feedback_name: [u32; 2],
    pub wf0: u32,
    pub wf4: u32,
    pub wf8: u32,
}

const _: () = {
    assert!(size_of::<ClientObject>() == 0xfc);
    assert!(offset_of!(ClientObject, id) == 0x04);
    assert!(offset_of!(ClientObject, kind) == 0x08);
    assert!(offset_of!(ClientObject, area) == 0x20);
    assert!(offset_of!(ClientObject, position) == 0x24);
    assert!(offset_of!(ClientObject, orientation) == 0x30);
    assert!(offset_of!(ClientObject, scale) == 0x4c);
    assert!(offset_of!(ClientObject, fire_forget_len) == 0x5a);
    assert!(offset_of!(ClientObject, fire_forget) == 0x5c);
    assert!(offset_of!(ClientObject, anim_base) == 0x68);
    assert!(offset_of!(ClientObject, effects) == 0x6c);
    assert!(offset_of!(ClientObject, array70) == 0x70);
    assert!(offset_of!(ClientObject, fade_day) == 0x80);
    assert!(offset_of!(ClientObject, fade_ms) == 0x84);
    assert!(offset_of!(ClientObject, fade_duration) == 0x88);
    assert!(offset_of!(ClientObject, fade_delay) == 0x8c);
    assert!(offset_of!(ClientObject, fade_state) == 0x90);
    assert!(offset_of!(ClientObject, fade_desired) == 0x91);
    assert!(offset_of!(ClientObject, fade_timed) == 0x94);
    assert!(offset_of!(ClientObject, alpha) == 0x98);
    assert!(offset_of!(ClientObject, wa4) == 0xa4);
    assert!(offset_of!(ClientObject, portrait) == 0xa8);
    assert!(offset_of!(ClientObject, portrait_id) == 0xb8);
    assert!(offset_of!(ClientObject, wbc) == 0xbc);
    assert!(offset_of!(ClientObject, shown) == 0xd4);
    assert!(offset_of!(ClientObject, ground_normal) == 0xd8);
    assert!(offset_of!(ClientObject, fade_locked) == 0xe4);
    assert!(offset_of!(ClientObject, feedback_name) == 0xe8);
    assert!(offset_of!(ClientObject, wf0) == 0xf0);
};

/// One visual effect on the object (a CSWCVisualEffectOnObject): the fields the list functions read.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectView {
    /// GetHardCodedEffectClass: the byte.
    pub class: u8,
    /// (set while the effect has something to show).
    pub w_a8: u32,
    pub w_bc: u32,
    pub w_c0: u32,
    pub w_e0: u32,
    /// : the visual effect's id (a word).
    pub id: u16,
    /// : the priority (a byte).
    pub priority: u8,
    /// : set for an effect that only shows in the dark.
    pub w_dc: u32,
    /// : the alpha the effect asks for.
    pub alpha: f32,
}

/// The calls the list functions make on one effect.
pub const EFFECT_PREPARE: u32 = 0x0087_1820;
pub const EFFECT_SHOW: u32 = 0x0087_10d0;
pub const EFFECT_DETACH: u32 = 0x0087_8050;
pub const EFFECT_ATTACH: u32 = 0x0087_8190;
pub const EFFECT_STOP: u32 = 0x0087_2300;
pub const EFFECT_START: u32 = 0x0087_1a10;
/// The object's dispatch table : ActivateHardCodedVisualWithHighestPriority (a derived class may override it).
pub const VF_ACTIVATE_HARD_CODED: u32 = 0xdc;

/// The hard-coded effect class looks for (the fade effect).
pub const FADE_EFFECT_CLASS: u8 = 0xd;

/// What the object's functions need from outside its block.
pub trait ObjectHost {
    fn world_time(&mut self) -> (u32, u32);
    /// CWorldTimer::GetSnapshotTimeDifference: the frame's span as the 64-bit value it returns.
    fn snapshot_difference(&mut self) -> u64;
    /// CWorldTimer::SubtractWorldTimes of `later` and `earlier`: (days, milliseconds).
    fn subtract_world_times(&mut self, later: (u32, u32), earlier: (u32, u32)) -> (u32, u32);
    /// The object's dispatch table (AsCreature): the creature's, or `None` for an object that is not one.
    fn creature_in_party(&mut self) -> Option<u32>;
    /// CSWCCreature::SetInParty with 0 on the object's creature.
    fn leave_party(&mut self);
    /// CClientExoApp::GetPlayerCreature: the ids of the party list at its / (each entry's
    /// first dword), or `None` without a player creature.
    fn player_party_ids(&mut self) -> Option<Vec<u32>>;
    /// CClientExoApp::GetPlayerCreatureId.
    fn player_creature_id(&mut self) -> u32;
    fn shadows_option(&mut self) -> u8;
    /// The visual effects in list order, head first (GetHead, then GetNext); a walk with GetPrev from the tail goes
    /// through them backwards. Read again where the engine reads a field again: the calls below may change them.
    fn effects(&mut self) -> Vec<EffectView>;
    /// A call on effect number `index` (list order): `function` is one of the `EFFECT_*` addresses, `args` what the
    /// exe pushes.
    fn effect_call(&mut self, index: usize, function: u32, args: &[u32]);
    fn area_is_dark(&mut self) -> bool;
    /// A call through the object's own dispatch table with one dword pushed.
    fn object_call_with(&mut self, slot: u32, arg: u32);
    /// A call through the object's own dispatch table (no arguments): slots `VF_SHADOWS_ON` and the like.
    fn object_call(&mut self, slot: u32);
    /// A call through the anim base's dispatch table: the dwords pushed, left to right; what it answers.
    fn anim_call(&mut self, slot: u32, args: &[u32]) -> u32;
    fn anim_function(&mut self, function: u32, args: &[u32]) -> u32;
    fn area_remove_object(&mut self, area: u32, id: u32);
    /// `CExoArrayList<unsigned long>::AddUnique` on the area's object list.
    fn area_add_object(&mut self, area: u32, id: u32);
    fn server_placeable(&mut self) -> Option<(u32, u32)>;
}

/// The anim base's Hilite and UnHilite (CSWCAnimBase).
pub const ANIM_HILITE: u32 = 0x0086_1400;
pub const ANIM_UNHILITE: u32 = 0x0086_1480;

/// Vector::operator==: every component equal as the x87 compares (-0 = 0, a NaN is never equal).
pub fn vector_equals(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| x == y)
}

/// The initial bytes of a fire-and-forget table entry (the constructor's loop: a word 0, the word at +4 0x2710, two
/// more zeros, 0x1f4, 1.0f and a last zero). The word store at +4 leaves the entry's bytes 6 and 7 as the allocator
/// had them (zero here).
pub fn fire_forget_entry() -> [u8; 0x1c] {
    let mut e = [0u8; 0x1c];
    e[4..6].copy_from_slice(&0x2710u16.to_le_bytes());
    e[0x10..0x14].copy_from_slice(&0x1f4u32.to_le_bytes());
    e[0x14..0x18].copy_from_slice(&1.0f32.to_bits().to_le_bytes());
    e
}

impl ClientObject {
    /// The block as bytes.
    pub fn to_bytes(&self) -> [u8; 0xfc] {
        unsafe { std::mem::transmute_copy(self) }
    }

    /// The block from bytes (any bit pattern is valid).
    pub fn from_bytes(bytes: &[u8; 0xfc]) -> ClientObject {
        unsafe { std::mem::transmute_copy(bytes) }
    }

    /// CSWCObject::CSWCObject for `kind`: CGameObject's dispatch table, id and type (the id is 0x7f000000), then
    /// the constructor's stores. `fire_forget` and `effects` are the addresses of the 8-entry table (`fire_forget_entry`
    /// each) and of the list object the constructor allocates; the CExoArrayList and the CExoString
    /// are empty, the portrait's resref blank. Fields the constructor does not write keep `dirty`'s values: the
    /// block is the allocator's, and the engine leaves them as they were.
    pub fn construct(dirty: ClientObject, kind: u8, fire_forget: u32, effects: u32) -> ClientObject {
        let mut o = dirty;
        o.vtable = VTABLE;
        o.id = INVALID_ID;
        o.kind = kind;
        o.position = [0.0; 3];
        o.orientation = [0.0; 3];
        o.effects = effects;
        o.array70 = [0, 0, 0];
        o.portrait = [0; 16];
        o.ground_normal = [0.0, 0.0, 1.0];
        o.feedback_name = [0, 0];
        o.wf4 = 0;
        o.area = 0;
        o.anim_base = 0;
        o.wf0 = 0;
        o.w64 = 0;
        o.w48 = 0;
        o.w4a = 0;
        o.w58 = 0;
        o.fire_forget_len = 8;
        o.fire_forget = fire_forget;
        o.b60 = 0;
        o.w1c = 0;
        o.scale = 1.0;
        o.fade_day = 0;
        o.fade_ms = 0;
        o.fade_state = 1;
        o.fade_desired = 1;
        o.alpha = 1.0;
        o.fade_timed = 0;
        o.w9c = 0;
        o.fade_duration = 0;
        o.wa0 = 0;
        o.wa4 = DEFAULT_A4;
        o.w0c = [0; 4];
        o.portrait_id = 0xffff;
        o.wba = 0x2710;
        o.wc8 = 0;
        o.wcc = 0;
        o.wd0 = 0;
        o.wc0 = 0;
        o.wc4 = 0;
        o.wbc = INVALID_ID;
        o.shown = 1;
        o.w7c = 0;
        o.fade_locked = 0;
        o.wf0 = 0;
        o.w50 = 0;
        o.w54 = 0;
        o.wf8 = 0;
        o
    }

    /// : the alpha of the fade effect with the lowest priority value (a byte below the best so far, which
    /// starts at 0xff), from `-1.0` when none counts. An effect counts when its class is the fade effect's, its
    /// is 0 and its is not.
    pub fn effect_alpha(&self, h: &mut impl ObjectHost) -> f32 {
        let mut best = 0xffu8;
        let mut alpha = -1.0f32;
        // GetPrev from the tail: the last effect first.
        for e in h.effects().into_iter().rev() {
            if e.class == FADE_EFFECT_CLASS && e.w_c0 == 0 && e.w_e0 != 0 && e.priority < best {
                alpha = e.alpha;
                best = e.priority;
            }
        }
        alpha
    }

    /// The effect alpha with `-1.0` read as 1.0 (the three places GetFinalFadeAlpha uses it; a NaN stays).
    fn effect_alpha_or_one(&self, h: &mut impl ObjectHost) -> f32 {
        let a = self.effect_alpha(h);
        if a == -1.0 { 1.0 } else { a }
    }

    /// CSWCObject::GetFinalFadeAlpha: for a creature the party members are always 1 (a player creature
    /// existing); otherwise the effect alpha when fading in is wanted, else 0. A creature with no
    /// player creature takes the effect alpha at once.
    pub fn final_fade_alpha(&self, h: &mut impl ObjectHost) -> f32 {
        let wanted_in = self.fade_desired == 1;
        if h.creature_in_party().is_none() {
            return if wanted_in { self.effect_alpha_or_one(h) } else { 0.0 };
        }
        match h.player_party_ids() {
            None => self.effect_alpha_or_one(h),
            Some(ids) => {
                if ids.contains(&self.id) {
                    1.0
                } else if wanted_in {
                    self.effect_alpha_or_one(h)
                } else {
                    0.0
                }
            }
        }
    }

    pub fn set_anim_alpha(&self, h: &mut impl ObjectHost, alpha: f32, flag: u8) -> u32 {
        if self.anim_base == 0 {
            return 0;
        }
        h.anim_call(AB_SET_ALPHA, &[alpha.to_bits(), flag as u32])
    }

    pub fn set_desired_fade_state(&mut self, h: &mut impl ObjectHost, desired: u8, timed: u32, duration: u32, delay: u32) {
        if self.fade_locked == 1 {
            return;
        }
        self.fade_desired = desired;
        self.fade_timed = timed;
        self.fade_duration = duration;
        self.fade_delay = delay;
        if timed != 0 {
            let (day, ms) = h.world_time();
            self.fade_day = day;
            self.fade_ms = ms;
        }
        let show = desired == 1;
        self.fade_calls(h, show);
        self.shown = show as u32;
    }

    /// The virtual calls SetDesiredFadeState and SetFadeState make for a shown (`show`) or hidden object with an anim
    /// base, by the shadows option.
    fn fade_calls(&self, h: &mut impl ObjectHost, show: bool) {
        if self.anim_base == 0 {
            return;
        }
        let option = h.shadows_option();
        if show {
            if option == 2 {
                h.object_call(VF_SHADOWS_ON);
                h.object_call(VF_HIDE_SHADOW_BLOB);
            } else if option == 1 {
                let player = h.player_creature_id();
                if self.id == player {
                    h.object_call(VF_SHADOWS_ON);
                    h.object_call(VF_HIDE_SHADOW_BLOB);
                } else {
                    h.object_call(VF_SHADOWS_OFF);
                    h.object_call(VF_SHOW_SHADOW_BLOB);
                }
            } else {
                h.object_call(VF_SHADOWS_OFF);
                h.object_call(VF_SHOW_SHADOW_BLOB);
            }
        } else if option == 2 {
            h.object_call(VF_SHADOWS_OFF);
            h.object_call(VF_HIDE_SHADOW_BLOB);
        } else if option == 1 {
            let _ = h.player_creature_id();
            h.object_call(VF_SHADOWS_OFF);
            h.object_call(VF_HIDE_SHADOW_BLOB);
        } else {
            h.object_call(VF_SHADOWS_OFF);
            h.object_call(VF_SHOW_SHADOW_BLOB);
        }
    }

    pub fn set_fade_state(&mut self, h: &mut impl ObjectHost, state: u8) {
        if self.fade_locked == 1 {
            return;
        }
        self.fade_state = state;
        let show = state == 1;
        self.fade_calls(h, show);
        self.shown = show as u32;
        self.fade_desired = show as u8;
        self.alpha = self.final_fade_alpha(h);
        self.set_anim_alpha(h, self.alpha, 0xff);
    }

    /// The seconds FadeObject steps by: the frame's span in milliseconds divided by 1000 (`__aulldiv`), the low
    /// dword.
    fn frame_units(h: &mut impl ObjectHost) -> u32 {
        (h.snapshot_difference() / 1000) as u32
    }

    /// CSWCObject::FadeObject: 1 once a settled timed fade has run its duration plus delay, else 0.
    ///
    /// Settled (state = wish): with the timer on, the time since the start (SubtractWorldTimes of the world time and
    /// /) compared with duration + delay. Otherwise one step: fading in adds `units / 2000.0` to the alpha
    /// while it is below the final alpha (state 2) and sets it to the final alpha (state 1) once it is not; fading
    /// out first waits for the delay, takes the object out of the party
    /// and takes `units / 2000.0` off while the alpha is above the final alpha (state 3), else sets it (state 0)
    /// restarts the timer, calls the anim base's dispatch table +4 with 0 when the fade was timed, and leaves the party
    /// again. The alpha is then held to 0..1 and handed to the anim base.
    #[allow(clippy::neg_cmp_op_on_partial_ord)] // the x87's unordered cases: a NaN takes the other branch
    pub fn fade_object(&mut self, h: &mut impl ObjectHost) -> bool {
        if self.fade_state == self.fade_desired {
            if self.fade_timed != 0 {
                let now = h.world_time();
                let (_, ms) = h.subtract_world_times(now, (self.fade_day, self.fade_ms));
                return ms >= self.fade_duration.wrapping_add(self.fade_delay);
            }
            return false;
        }
        let units = Self::frame_units(h);
        if self.fade_desired == 1 {
            let final_alpha = self.final_fade_alpha(h);
            // fcompp: C0 is set when alpha < final or unordered.
            if !(self.alpha >= final_alpha) {
                self.alpha = (f64::from(units) / 2000.0 + f64::from(self.alpha)) as f32;
                self.fade_state = 2;
            } else {
                self.alpha = self.final_fade_alpha(h);
                self.fade_state = 1;
            }
        } else if self.fade_desired == 0 {
            if self.fade_delay != 0 {
                let now = h.world_time();
                let (_, ms) = h.subtract_world_times(now, (self.fade_day, self.fade_ms));
                if ms <= self.fade_delay {
                    return false;
                }
            }
            if h.creature_in_party().is_some_and(|p| p != 0) {
                h.leave_party();
            }
            let final_alpha = self.final_fade_alpha(h);
            // Above or unordered: a step down.
            if !(self.alpha <= final_alpha) {
                self.alpha = (f64::from(self.alpha) - f64::from(units) / 2000.0) as f32;
                self.fade_state = 3;
            } else {
                self.alpha = self.final_fade_alpha(h);
                self.fade_state = 0;
                if self.fade_timed != 0 {
                    let (day, ms) = h.world_time();
                    self.fade_day = day;
                    self.fade_ms = ms;
                    h.anim_call(AB_CLOSE, &[0]);
                }
                if h.creature_in_party().is_some_and(|p| p != 0) {
                    h.leave_party();
                }
            }
        }
        // Below 0 is 0, above 1 is 1, a NaN stays (what `clamp` does).
        self.alpha = self.alpha.clamp(0.0, 1.0);
        self.set_anim_alpha(h, self.alpha, 0xff);
        false
    }

    pub fn set_area(&mut self, h: &mut impl ObjectHost, area: u32) {
        if self.area != area {
            if self.area != 0 {
                h.area_remove_object(self.area, self.id);
            }
            if area != 0 {
                h.area_add_object(area, self.id);
                self.set_object_visibility_on_set_area(h);
            }
        }
        self.area = area;
    }

    pub fn set_object_visibility_on_set_area(&mut self, h: &mut impl ObjectHost) {
        if !matches!(self.kind, TYPE_PLACEABLE | TYPE_DOOR | TYPE_ITEM) {
            return;
        }
        if self.kind == TYPE_PLACEABLE
            && let Some((w498, w49c)) = h.server_placeable()
            && w498 != 0
            && w49c == 0
        {
            return;
        }
        let mut hidden = true;
        if !vector_equals(self.position, [0.0; 3]) {
            self.set_fade_state(h, 1);
            self.set_desired_fade_state(h, 1, 0, 0, 0);
            hidden = false;
        }
        if hidden {
            self.set_fade_state(h, 0);
            self.set_desired_fade_state(h, 0, 0, 0, 0);
        }
    }

    /// CSWCObject::RemoveShadowBlob: with an anim base, its dispatch table, and too once is set.
    pub fn remove_shadow_blob(&self, h: &mut impl ObjectHost) {
        if self.anim_base == 0 {
            return;
        }
        h.anim_call(AB_REMOVE_BLOB_A8, &[]);
        if self.shown != 0 {
            h.anim_call(AB_REMOVE_BLOB_B8, &[]);
        }
    }

    pub fn set_ground_normal(&mut self, h: &mut impl ObjectHost, normal: [f32; 3]) -> Option<[u32; 4]> {
        self.ground_normal = normal;
        if self.anim_base == 0 {
            return None;
        }
        let q = rotation_arc([0.0, 0.0, 1.0], normal).map(f32::to_bits);
        h.anim_call(AB_GROUND_ROTATION, &q);
        Some(q)
    }

    fn effect_at(h: &mut impl ObjectHost, index: usize) -> EffectView {
        h.effects()[index]
    }

    /// CSWCObject::StopAllVisualEffects (0x7f09f0): StopVisualEffect(1) on every effect, head to tail.
    pub fn stop_all_visual_effects(&self, h: &mut impl ObjectHost) {
        for i in 0..h.effects().len() {
            h.effect_call(i, EFFECT_STOP, &[1]);
        }
    }

    /// CSWCObject::RefreshVisualEffects: every effect with clear and set is prepared
    /// and shown (ShowVisualEffect(0)); answers 1.
    pub fn refresh_visual_effects(&self, h: &mut impl ObjectHost) -> u32 {
        for i in 0..h.effects().len() {
            let e = Self::effect_at(h, i);
            if e.w_c0 == 0 && e.w_a8 != 0 {
                h.effect_call(i, EFFECT_PREPARE, &[]);
                h.effect_call(i, EFFECT_SHOW, &[0]);
            }
        }
        1
    }

    pub fn detach_visual_effects(&self, h: &mut impl ObjectHost) {
        for i in 0..h.effects().len() {
            let e = Self::effect_at(h, i);
            if e.w_c0 == 0 && e.w_a8 != 0 {
                h.effect_call(i, EFFECT_DETACH, &[]);
            }
        }
    }

    pub fn re_attach_visual_effects(&self, h: &mut impl ObjectHost) {
        for i in 0..h.effects().len() {
            let e = Self::effect_at(h, i);
            if e.w_c0 == 0 && e.w_a8 != 0 {
                h.effect_call(i, EFFECT_ATTACH, &[]);
            }
        }
    }

    pub fn has_visual_effect_applied(&self, h: &mut impl ObjectHost, id: u32) -> u32 {
        h.effects().iter().rev().any(|e| u32::from(e.id) == id) as u32
    }

    pub fn detach_visual_effects_matching_hard_coded_class(&self, h: &mut impl ObjectHost, pivot: usize) {
        let class = Self::effect_at(h, pivot).class;
        if class == 7 {
            return;
        }
        for i in (0..h.effects().len()).rev() {
            let e = Self::effect_at(h, i);
            if class == e.class && pivot != i && e.priority != 0 && e.w_c0 == 0 {
                if e.w_e0 != 0 {
                    h.effect_call(i, EFFECT_DETACH, &[]);
                }
                return;
            }
        }
    }

    pub fn delete_visual_effect(&self, h: &mut impl ObjectHost, id: u16) -> bool {
        let Some(found) = (0..h.effects().len()).find(|&i| {
            let e = Self::effect_at(h, i);
            e.id == id && e.w_c0 == 0
        }) else {
            return false;
        };
        self.detach_visual_effects_matching_hard_coded_class(h, found);
        h.effect_call(found, EFFECT_STOP, &[1]);
        let class = Self::effect_at(h, found).class;
        h.object_call_with(VF_ACTIVATE_HARD_CODED, class as u32);
        true
    }

    pub fn activate_hard_coded_visual_with_highest_priority(&self, h: &mut impl ObjectHost, class: u8) {
        let mut best = 0xffu8;
        let mut best_index: Option<usize> = None;
        for i in 0..h.effects().len() {
            let e = Self::effect_at(h, i);
            if e.w_c0 != 0 || e.class != class {
                continue;
            }
            if e.priority == 0 {
                if e.w_dc != 0 && !h.area_is_dark() {
                    if Self::effect_at(h, i).w_e0 != 0 {
                        h.effect_call(i, EFFECT_DETACH, &[]);
                    }
                    continue;
                }
                if Self::effect_at(h, i).w_e0 == 0 {
                    h.effect_call(i, EFFECT_ATTACH, &[]);
                }
            } else if e.priority <= best {
                best = e.priority;
                best_index = Some(i);
            }
        }
        for i in 0..h.effects().len() {
            let e = Self::effect_at(h, i);
            if e.w_c0 != 0 || e.class != class || e.priority == 0 {
                continue;
            }
            if Some(i) == best_index {
                if e.class == 4 {
                    if e.w_dc == 0 || h.area_is_dark() {
                        if Self::effect_at(h, i).w_bc != 0 {
                            h.effect_call(i, EFFECT_START, &[]);
                        }
                        if Self::effect_at(h, i).w_e0 == 0 {
                            h.effect_call(i, EFFECT_ATTACH, &[]);
                        }
                    } else {
                        let now = Self::effect_at(h, i);
                        if now.w_e0 != 0 && now.w_bc == 0 {
                            h.effect_call(i, EFFECT_STOP, &[0]);
                        }
                    }
                } else if Self::effect_at(h, i).w_e0 == 0 {
                    h.effect_call(i, EFFECT_ATTACH, &[]);
                }
            } else if Self::effect_at(h, i).w_e0 != 0 {
                h.effect_call(i, EFFECT_DETACH, &[]);
            }
        }
    }

    pub fn hilite(&self, h: &mut impl ObjectHost, colour_pointer: u32, slot: u8, extra: u32) -> u32 {
        if self.anim_base == 0 {
            return 0;
        }
        h.anim_function(ANIM_HILITE, &[colour_pointer, slot as u32, extra])
    }

    pub fn unhilite(&self, h: &mut impl ObjectHost, slot: u8) -> u32 {
        if self.anim_base == 0 {
            return 0;
        }
        h.anim_function(ANIM_UNHILITE, &[slot as u32])
    }

    pub fn anim_slot_a0(&self, h: &mut impl ObjectHost) -> u32 {
        if self.anim_base == 0 { 0 } else { h.anim_call(AB_SLOT_A0, &[]) }
    }

    pub fn anim_slot_20(&self, h: &mut impl ObjectHost, flag: u8) -> u32 {
        if self.anim_base == 0 { 0 } else { h.anim_call(AB_SLOT_20, &[flag as u32]) }
    }

    pub fn enable_bumped_out_shell(&self, h: &mut impl ObjectHost, first_argument_pointer: u32, fifth: f32) -> u32 {
        if self.anim_base == 0 { 0 } else { h.anim_call(AB_BUMPED_OUT_SHELL, &[first_argument_pointer, fifth.to_bits()]) }
    }

    pub fn get_model(&self, h: &mut impl ObjectHost, part: u8) -> u32 {
        if self.anim_base == 0 { 0 } else { h.anim_call(AB_GET_MODEL, &[part as u32]) }
    }

    pub fn attach_to_scene(&self, h: &mut impl ObjectHost, scene: u32) {
        if self.anim_base != 0 {
            h.anim_call(AB_ATTACH, &[scene]);
        }
    }

    /// CSWCObject::GetCameraFollowPart: the anim base's dispatch table +8 with 0xff, with no test of the anim
    /// base.
    pub fn camera_follow_part(&self, h: &mut impl ObjectHost) -> u32 {
        h.anim_call(AB_GET_MODEL, &[0xff])
    }

    /// GetProperty0x68: the anim base.
    pub fn property_68(&self) -> u32 {
        self.anim_base
    }

    pub fn portrait_id(&self) -> u16 {
        self.portrait_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        calls: Vec<String>,
        time: (u32, u32),
        span: u64,
        creature: Option<u32>,
        party: Option<Vec<u32>>,
        player: u32,
        option: u8,
        effects: Vec<EffectView>,
        dark: bool,
    }

    impl ObjectHost for Host {
        fn world_time(&mut self) -> (u32, u32) {
            self.time
        }
        fn snapshot_difference(&mut self) -> u64 {
            self.span
        }
        fn subtract_world_times(&mut self, later: (u32, u32), earlier: (u32, u32)) -> (u32, u32) {
            (later.0.wrapping_sub(earlier.0), later.1.wrapping_sub(earlier.1))
        }
        fn creature_in_party(&mut self) -> Option<u32> {
            self.creature
        }
        fn leave_party(&mut self) {
            self.calls.push("leave".into());
        }
        fn player_party_ids(&mut self) -> Option<Vec<u32>> {
            self.party.clone()
        }
        fn player_creature_id(&mut self) -> u32 {
            self.player
        }
        fn shadows_option(&mut self) -> u8 {
            self.option
        }
        fn effects(&mut self) -> Vec<EffectView> {
            self.effects.clone()
        }
        fn effect_call(&mut self, index: usize, _function: u32, args: &[u32]) {
            if args.is_empty() {
                self.calls.push(format!("effect {index}"));
            } else {
                self.calls.push(format!("effect {index} {args:x?}"));
            }
        }
        fn area_is_dark(&mut self) -> bool {
            self.dark
        }
        fn object_call_with(&mut self, slot: u32, arg: u32) {
            self.calls.push(format!("object {slot:#x} {arg}"));
        }
        fn object_call(&mut self, slot: u32) {
            self.calls.push(format!("object {slot:#x}"));
        }
        fn anim_call(&mut self, slot: u32, args: &[u32]) -> u32 {
            self.calls.push(format!("anim {slot:#x} {args:x?}"));
            0
        }
        fn anim_function(&mut self, function: u32, args: &[u32]) -> u32 {
            self.calls.push(format!("fn {function:#x} {args:x?}"));
            1
        }
        fn area_remove_object(&mut self, area: u32, id: u32) {
            self.calls.push(format!("remove {area:#x} {id:#x}"));
        }
        fn area_add_object(&mut self, area: u32, id: u32) {
            self.calls.push(format!("add {area:#x} {id:#x}"));
        }
        fn server_placeable(&mut self) -> Option<(u32, u32)> {
            None
        }
    }

    fn object() -> ClientObject {
        let z = ClientObject::from_bytes(&[0u8; 0xfc]);
        ClientObject::construct(z, 5, 0x1000, 0x2000)
    }

    #[test]
    fn the_constructor_leaves_expected_values() {
        // Read from stores: the fade on and settled, alpha 1, the invalid id, 2.1.
        let o = object();
        assert_eq!((o.fade_state, o.fade_desired, o.alpha, o.shown, o.fade_locked), (1, 1, 1.0, 1, 0));
        assert_eq!((o.portrait_id, o.wba, o.wbc, o.wa4), (0xffff, 0x2710, 0x7f00_0000, 2.1));
        assert_eq!((o.fire_forget_len, o.ground_normal, o.scale), (8, [0.0, 0.0, 1.0], 1.0));
        assert_eq!(o.to_bytes().len(), 0xfc);
        assert_eq!(ClientObject::from_bytes(&o.to_bytes()), o);
        let e = fire_forget_entry();
        assert_eq!((e[4], e[5], e[0x10], e[0x11], e[0x17]), (0x10, 0x27, 0xf4, 0x01, 0x3f));
    }

    #[test]
    fn fading_out_steps_the_alpha_down_by_the_frame_in_half_seconds() {
        let mut o = object();
        let mut h = Host { span: 500_000, option: 2, ..Host::default() };
        o.set_desired_fade_state(&mut h, 0, 0, 0, 0);
        assert_eq!(o.fade_desired, 0);
        assert!(!o.fade_object(&mut h));
        // 500000 / 1000 = 500 units; 500 / 2000.0 = 0.25 off 1.0, state 3.
        assert_eq!((o.alpha, o.fade_state), (0.75, 3));
        h.span = 4_000_000;
        o.fade_object(&mut h);
        // 4000 / 2000 = 2 off 0.75, held at 0; the final alpha (0) is reached the step after.
        assert_eq!(o.alpha, 0.0);
        o.fade_object(&mut h);
        assert_eq!((o.alpha, o.fade_state), (0.0, 0));
    }

    #[test]
    fn party_members_stay_in() {
        let mut o = object();
        o.id = 0x7f00_0001;
        let mut h = Host { creature: Some(0), party: Some(vec![5, 0x7f00_0001]), ..Host::default() };
        o.fade_desired = 0;
        assert_eq!(o.final_fade_alpha(&mut h), 1.0);
        h.party = Some(vec![5]);
        assert_eq!(o.final_fade_alpha(&mut h), 0.0);
    }

    #[test]
    fn the_effect_alpha_takes_the_lowest_priority() {
        let o = object();
        let fx = |priority, alpha| EffectView { class: FADE_EFFECT_CLASS, w_e0: 1, priority, alpha, ..EffectView::default() };
        let mut h = Host { effects: vec![fx(9, 0.5), fx(3, 0.25), fx(0xff, 0.75)], ..Host::default() };
        assert_eq!(o.effect_alpha(&mut h), 0.25);
        // Equal priorities: the walk is tail to head and the first it meets stays.
        h.effects = vec![fx(3, 0.5), fx(3, 0.25)];
        assert_eq!(o.effect_alpha(&mut h), 0.25);
        h.effects.clear();
        assert_eq!(o.effect_alpha(&mut h), -1.0);
        // -1.0 reads as fully in.
        assert_eq!(o.final_fade_alpha(&mut h), 1.0);
    }

    #[test]
    fn shadow_calls_follow_the_option() {
        let mut o = object();
        o.anim_base = 0x5000;
        let mut h = Host { option: 1, player: o.id, ..Host::default() };
        o.set_desired_fade_state(&mut h, 1, 0, 0, 0);
        assert_eq!(h.calls, ["object 0x110", "object 0x108"]);
        h.calls.clear();
        h.player = 5;
        o.set_desired_fade_state(&mut h, 1, 0, 0, 0);
        assert_eq!(h.calls, ["object 0x114", "object 0x104"]);
    }

    #[test]
    fn the_highest_priority_effect_of_a_class_is_the_one_attached() {
        let o = object();
        let fx = |id, priority, attached| EffectView { class: 3, id, priority, w_e0: attached, w_a8: 1, ..EffectView::default() };
        // Priorities 5, 2 and 2: the later of the equal ones is kept (<=), the others are detached when attached.
        let mut h = Host { effects: vec![fx(1, 5, 1), fx(2, 2, 0), fx(3, 2, 0)], ..Host::default() };
        o.activate_hard_coded_visual_with_highest_priority(&mut h, 3);
        assert_eq!(h.calls, ["effect 0", "effect 2"]);
        // Delete: the effect with the id found, the next of its class (from the tail) detached when attached, then
        // stop, then the object's dispatch table with the class.
        h.calls.clear();
        h.effects[2].w_e0 = 1;
        assert!(o.delete_visual_effect(&mut h, 2));
        assert_eq!(h.calls, ["effect 2", "effect 1 [1]", "object 0xdc 3"]);
        assert!(!o.delete_visual_effect(&mut h, 9));
        assert_eq!(o.has_visual_effect_applied(&mut h, 3), 1);
        assert_eq!(o.has_visual_effect_applied(&mut h, 0x10003), 0);
    }

    #[test]
    fn the_ground_normal_turns_the_blob() {
        let mut o = object();
        let mut h = Host::default();
        assert_eq!(o.set_ground_normal(&mut h, [0.0, 0.0, 1.0]), None);
        o.anim_base = 1;
        let q = o.set_ground_normal(&mut h, [0.0, 0.0, 1.0]).unwrap();
        assert_eq!(q.map(f32::from_bits), [1.0, 0.0, 0.0, 0.0]);
    }
}
