//! CSWSDoor (0x424 bytes): a door. Loaded from a UTD or a GIT "Door List" struct by LoadDoor
//! a GIT entry loads its template with LoadDoor and then reads the
//! GIT's own fields over it.

use crate::gff::{Reader, Reads};
use crate::loc::{Loc, Talk};
use crate::object::{self, Object, ObjectId, resref_of_text, resref_text};
use crate::rules::{self, Rules, Table};

/// The scripts in slot order.
pub const SCRIPTS: [&str; 15] = [
    "OnOpen",
    "OnClosed",
    "OnDamaged",
    "OnDeath",
    "OnDisarm",
    "OnHeartbeat",
    "OnLock",
    "OnMeleeAttacked",
    "OnSpellCastAt",
    "OnTrapTriggered",
    "OnUnlock",
    "OnUserDefined",
    "OnClick",
    "OnDialog",
    "OnFailToOpen",
];

/// The scripts in LoadDoor's order: (label, slot it reads its default from, slot it sets).
/// OnDamaged's default is OnClosed's slot (as the game has it).
const SCRIPT_READS: [(&str, usize, usize); 15] = [
    ("OnClosed", 1, 1),
    ("OnDamaged", 1, 2),
    ("OnDeath", 3, 3),
    ("OnDisarm", 4, 4),
    ("OnHeartbeat", 5, 5),
    ("OnLock", 6, 6),
    ("OnMeleeAttacked", 7, 7),
    ("OnOpen", 0, 0),
    ("OnSpellCastAt", 8, 8),
    ("OnTrapTriggered", 9, 9),
    ("OnUnlock", 10, 10),
    ("OnUserDefined", 11, 11),
    ("OnClick", 12, 12),
    ("OnFailToOpen", 14, 14),
    ("OnDialog", 13, 13),
];
const TRAP_SCRIPT: usize = 9;
/// portraits.2da's door portrait, for a door without one.
const DEFAULT_PORTRAIT: u16 = 0x22e;

/// : a disarm DC with the difficulty's adjustment, as a byte, at least 1 (LoadDoor's
/// default for DisarmDC, and what SaveDoor writes): object_life's lift.
pub fn adjusted_disarm_dc(dc: u8, adjust: i32) -> u8 {
    crate::object_life::trap_dc_byte(dc, adjust)
}

/// : likewise for the detect DC (compared as an int before it is cut to a byte).
pub fn adjusted_detect_dc(dc: u8, adjust: i32) -> u8 {
    crate::object_life::trap_dc_int(dc as i32, adjust) as u8
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Door {
    pub object: Object,
    pub pc_level_at_spawn: u8,
    /// Script names, in `SCRIPTS` order.
    pub scripts: [Vec<u8>; 15],
    /// doortypes.2da row (0: a generic door).
    pub appearance: u8,
    /// genericdoors.2da row.
    pub generic_type: u8,
    /// Lowercased.
    pub conversation: [u8; 16],
    /// Float bits: the way the door faces (radians).
    pub bearing: u32,
    /// (float bits, w x y z): the orientation SetOrientation keeps, which turns the
    /// door's walkmeshes.
    pub orientation_quaternion: [u32; 4],
    pub faction: u32,
    pub fort: u8,
    pub reflex: u8,
    pub will: u8,
    pub open_lock_dc: u8,
    pub close_lock_dc: u8,
    pub secret_door_dc: u8,
    pub hardness: u8,
    pub locked: u32,
    pub lockable: u32,
    pub open_lock_diff: u8,
    pub open_lock_diff_mod: u8,
    pub owner_demolitions: u32,
    pub use_tweak_color: u8,
    pub tweak_color: u32,
    /// The saved open state and the current one (0 closed, 1 and 2 open either way, 3
    /// destroyed).
    pub open_state: u8,
    pub current_open_state: u8,
    pub key_name: Vec<u8>,
    pub key_required: u32,
    pub trap_flag: u32,
    pub disarm_dc: u8,
    pub trap_detect_dc: u8,
    pub auto_remove_key: u32,
    pub trap_type: u8,
    pub trap_disarmable: u32,
    pub trap_detectable: u32,
    pub trap_one_shot: u32,
    pub visible_model: u32,
    pub linked_to_flags: u8,
    pub linked_to: Vec<u8>,
    pub linked_to_module: Vec<u8>,
    pub loc_name: Loc,
    pub description: Loc,
    pub load_screen_id: u16,
    pub is_static: u32,
    pub precise_use: u32,
    pub transition_destination: Loc,
    /// CSWSObject, which PostProcess clears around applying the hardness effect.
    pub applying_hardness: u32,
    /// Not the game's: PostProcess's hardness effect (ApplyEffect), not modelled yet.
    pub hardness_effect_pending: bool,
}

impl Door {
    /// CSWSDoor::CSWSDoor.
    pub fn new(id: ObjectId) -> Door {
        Door {
            object: Object { animation: 0x2726, ..Object::new(id) },
            pc_level_at_spawn: 0,
            scripts: std::array::from_fn(|_| b"default".to_vec()),
            appearance: 0,
            generic_type: 0,
            conversation: [0; 16],
            bearing: 0,
            orientation_quaternion: [1.0f32, 0.0, 0.0, 0.0].map(f32::to_bits),
            faction: 0,
            fort: 0,
            reflex: 0,
            will: 0,
            open_lock_dc: 0,
            close_lock_dc: 0,
            secret_door_dc: 0,
            hardness: 0,
            locked: 0,
            lockable: 0,
            open_lock_diff: 1,
            open_lock_diff_mod: 0,
            owner_demolitions: 0,
            use_tweak_color: 0,
            tweak_color: 0,
            open_state: 0,
            current_open_state: 0,
            key_name: Vec::new(),
            key_required: 0,
            trap_flag: 0,
            disarm_dc: 0,
            trap_detect_dc: 0,
            auto_remove_key: 0,
            trap_type: 0xff,
            trap_disarmable: 1,
            trap_detectable: 1,
            trap_one_shot: 1,
            visible_model: 1,
            linked_to_flags: 0,
            linked_to: Vec::new(),
            linked_to_module: Vec::new(),
            loc_name: Loc::default(),
            description: Loc::default(),
            load_screen_id: 0,
            is_static: 0,
            precise_use: 0,
            transition_destination: Loc::default(),
            applying_hardness: 0,
            hardness_effect_pending: false,
        }
    }

    /// CSWSDoor::SetOpenState(state, keep): a door without a visible model is always
    /// state 3; the current state, the saved one too unless `keep`, then the state's animation.
    /// CSWSDoor::SetOrientation: keeps the quaternion and faces where it turns the y
    /// axis, flattened (z 0) and normalized, or (0, 1, 0) when that is no longer than 0.01
    /// (its squared length, a float, at most 0.0001, or NaN).
    pub fn set_orientation(&mut self, q: [f32; 4]) {
        self.orientation_quaternion = q.map(f32::to_bits);
        let mut facing = object::ydir(q);
        facing[2] = 0.0;
        let facing = if object::sum_of_squares(facing) as f64 > 1e-4f32 as f64 { object::normalize(facing) } else { [0.0, 1.0, 0.0] };
        self.object.set_orientation(facing.map(f32::to_bits));
    }

    pub fn set_open_state(&mut self, state: u8, keep: bool) {
        let state = if self.visible_model == 0 { 3 } else { state };
        self.current_open_state = state;
        if !keep {
            self.open_state = state;
        }
        let animation = match state {
            0 => Some(0x2726),
            1 => Some(0x2742),
            2 => Some(0x2743),
            3 => Some(0x2758),
            _ => None,
        };
        if let Some(a) = animation {
            self.object.set_animation(a);
        }
    }

    pub fn load<R: Reader + ?Sized>(&mut self, r: &R, s: u32, from_template: bool, talk: &dyn Talk, rules: &dyn Rules) -> u32 {
        self.appearance = r.dword(s, "Appearance", self.appearance as u32).1 as u8;
        self.generic_type = r.byte(s, "GenericType", self.generic_type).1;
        let state = r.byte(s, "OpenState", self.open_state).1;
        self.set_open_state(state, false);
        self.auto_remove_key = r.byte(s, "AutoRemoveKey", self.auto_remove_key as u8).1 as u32;
        self.bearing = r.float(s, "Bearing", self.bearing).1;
        self.faction = r.dword(s, "Faction", self.faction).1;
        self.fort = r.byte(s, "Fort", self.fort).1;
        self.will = r.byte(s, "Will", self.will).1;
        self.reflex = r.byte(s, "Ref", self.reflex).1;
        let hp = r.short(s, "HP", self.object.max_hp as u16).1;
        self.object.max_hp = hp as i16 as i32 as u32;
        let current = r.short(s, "CurrentHP", self.object.current_hit_points() as u16).1 as i16 as i32;
        let max = self.object.max_hp as u16 as i16 as i32;
        self.object.set_current_hp(if from_template && current > max { max } else { current });
        let (found, mut plot) = r.byte(s, "Invulnerable", self.object.plot as u8);
        if !found {
            plot = r.byte(s, "Plot", self.object.plot as u8).1;
        }
        let is_static = r.byte(s, "Static", 0).1;
        if is_static != 0 {
            plot = 1;
        }
        self.is_static = is_static as u32;
        self.object.plot = plot as u32;
        self.object.not_blastable = r.byte(s, "NotBlastable", self.object.not_blastable as u8).1 as u32;
        self.object.min_one_hp = r.byte(s, "Min1HP", self.object.min_one_hp as u8).1 as u32;
        self.key_name = r.text(s, "KeyName", &self.key_name.clone()).1;
        self.key_required = r.byte(s, "KeyRequired", self.key_required as u8).1 as u32;
        self.open_lock_dc = r.byte(s, "OpenLockDC", 0).1;
        self.open_lock_diff = r.byte(s, "OpenLockDiff", self.open_lock_diff).1;
        self.open_lock_diff_mod = r.char(s, "OpenLockDiffMod", self.open_lock_diff_mod).1;
        self.close_lock_dc = r.byte(s, "CloseLockDC", self.close_lock_dc).1;
        self.secret_door_dc = r.byte(s, "SecretDoorDC", self.secret_door_dc).1;
        self.object.tag = object::read_tag(r, s, &self.object.tag.clone());
        self.conversation = r.resref(s, b"Conversation", [0; 16]).1.map(|b| b.to_ascii_lowercase());
        let portrait_id = r.word(s, "PortraitId", 0xffff).1;
        if portrait_id < 0xfffe {
            self.object.set_portrait_id(if portrait_id == 0 { DEFAULT_PORTRAIT } else { portrait_id }, rules);
        } else {
            let portrait = r.resref(s, b"Portrait", [0; 16]).1.map(|b| b.to_ascii_lowercase());
            if portrait[0] != 0 {
                self.object.set_portrait(portrait);
            } else {
                self.object.set_portrait_id(DEFAULT_PORTRAIT, rules);
            }
        }
        self.hardness = r.byte(s, "Hardness", 0).1;
        self.loc_name = Loc::read(r, s, "LocName", &Loc::default(), talk).1;
        self.description = Loc::read(r, s, "Description", &Loc::default(), talk).1;
        for (label, from, to) in SCRIPT_READS {
            // ReadFieldCResRef(label, CResRef(the default slot's text)), assigned as the name
            // as stored (CopyToString).
            let default = resref_of_text(&self.scripts[from]);
            self.scripts[to] = resref_text(&r.resref(s, label.as_bytes(), default).1);
        }
        self.trap_type = r.byte(s, "TrapType", self.trap_type).1;
        let trap_script = &self.scripts[TRAP_SCRIPT];
        if trap_script.is_empty() || trap_script == b"default" {
            self.scripts[TRAP_SCRIPT] = rules::string_or(rules, Table::Traps, self.trap_type as i32, "MineScript", b"").0;
        }
        self.trap_disarmable = r.byte(s, "TrapDisarmable", self.trap_disarmable as u8).1 as u32;
        self.trap_detectable = r.byte(s, "TrapDetectable", self.trap_detectable as u8).1 as u32;
        let adjust = rules::difficulty_adjust(rules);
        self.disarm_dc = r.byte(s, "DisarmDC", adjusted_disarm_dc(self.disarm_dc, adjust)).1;
        self.trap_detect_dc = r.byte(s, "TrapDetectDC", adjusted_detect_dc(self.trap_detect_dc, adjust)).1;
        self.owner_demolitions = r.int(s, "OwnerDemolitionsSkill", 0).1;
        self.trap_flag = r.byte(s, "TrapFlag", self.trap_flag as u8).1 as u32;
        self.trap_one_shot = r.byte(s, "TrapOneShot", self.trap_one_shot as u8).1 as u32;
        self.locked = r.byte(s, "Locked", self.locked as u8).1 as u32;
        self.lockable = r.byte(s, "Lockable", self.lockable as u8).1 as u32;
        self.linked_to_flags = r.byte(s, "LinkedToFlags", 0).1;
        self.linked_to = r.text(s, "LinkedTo", b"").1;
        self.use_tweak_color = r.byte(s, "UseTweakColor", 0).1;
        self.tweak_color = r.dword(s, "TweakColor", 0).1;
        self.pc_level_at_spawn = r.byte(s, "PCLevelAtSpawn", 0).1;
        let current = self.transition_destination.clone();
        self.transition_destination = Loc::read(r, s, "TransitionDestination", &current, talk).1;
        let (found, module) = r.resref(s, b"LinkedToModule", [0; 16]);
        if found != 0 {
            self.linked_to_module = resref_text(&module.map(|b| b.to_ascii_lowercase()));
        }
        self.load_screen_id = r.word(s, "LoadScreenID", 0).1;
        if self.appearance != 0 {
            self.visible_model = rules::int_or(rules, Table::DoorTypes, self.appearance as i32, "VisibleModel", 1) as u32;
            self.precise_use = 0;
        } else {
            self.precise_use = (rules::int_or(rules, Table::GenericDoors, self.generic_type as i32, "PreciseUse", 0) != 0) as u32;
        }
        self.post_process(rules);
        1
    }

    /// CSWSDoor::PostProcess: object_life's lift (the hardness effect, which is left
    /// pending here; a door without a visible model destroyed (state 3, kept) and plot; a static
    /// door whose genericdoors.2da StaticAnim is "busted" plays that).
    fn post_process(&mut self, rules: &dyn Rules) {
        struct Finish<'r> {
            rules: &'r dyn Rules,
            hardness: bool,
        }
        impl crate::object_life::door::Finish for Finish<'_> {
            fn apply_hardness(&mut self, _: u8) {
                self.hardness = true;
            }
            fn static_anim(&mut self, row: u8) -> Option<Vec<u8>> {
                let (animation, found) = rules::string_or(self.rules, Table::GenericDoors, row as i32, "StaticAnim", b"");
                found.then_some(animation)
            }
        }
        let mut f = Finish { rules, hardness: false };
        crate::object_life::door::post_process(self, &mut f);
        if f.hardness {
            // ApplyEffect is the effects' (not modelled here); is 0 again after it.
            self.hardness_effect_pending = true;
            self.applying_hardness = 0;
        }
    }

    /// own reads, with templates, after LoadFromTemplate has loaded the UTD with
    /// LoadDoor: TransitionDestination (if there), LinkedTo, LinkedToFlags, LinkedToModule (as
    /// read), UseTweakColor, TweakColor, and the tag if there. Without templates (a saved GIT)
    /// the entry is LoadDoor alone. (It also files the door in the module's tag table.)
    pub fn load_git_fields<R: Reader + ?Sized>(&mut self, r: &R, s: u32, talk: &dyn Talk) {
        if r.loc_string(s, b"TransitionDestination").0 != 0 {
            self.transition_destination = Loc::read(r, s, "TransitionDestination", &Loc::default(), talk).1;
        }
        self.linked_to = r.text(s, "LinkedTo", b"").1;
        self.linked_to_flags = r.byte(s, "LinkedToFlags", 0).1;
        // CResRef::CopyToString: the name as read (not lowercased).
        self.linked_to_module = resref_text(&r.resref(s, b"LinkedToModule", [0; 16]).1);
        self.use_tweak_color = r.byte(s, "UseTweakColor", 0).1;
        self.tweak_color = r.dword(s, "TweakColor", 0).1;
        let (found, tag) = r.text(s, "Tag", b"");
        if found {
            self.object.tag = tag.to_ascii_lowercase();
        }
    }
}
