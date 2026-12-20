//! CSWSPlaceable (0x4b0 bytes): a placeable (a container, a terminal, scenery). Loaded from a
//! UTP or a GIT "Placeable List" struct by LoadPlaceable.

use crate::gff::{Reader, Reads};
use crate::item::Item;
use crate::loc::{Loc, Talk};
use crate::object::{self, INVALID, Object, ObjectId, resref_text};
use crate::rules::{self, Rules, Table};

/// The scripts in slot order.
pub const SCRIPTS: [&str; 17] = [
    "OnClosed",
    "OnDamaged",
    "OnDeath",
    "OnDisarm",
    "OnHeartbeat",
    "OnInvDisturbed",
    "OnLock",
    "OnMeleeAttacked",
    "OnOpen",
    "OnSpellCastAt",
    "OnTrapTriggered",
    "OnUnlock",
    "OnUsed",
    "OnUserDefined",
    "OnDialog",
    "OnEndDialogue",
    "OnFailToOpen",
];

/// The scripts in load (and save) order: (label, slot).
const SCRIPT_ORDER: [(&str, usize); 17] = [
    ("OnClosed", 0),
    ("OnDamaged", 1),
    ("OnDeath", 2),
    ("OnDisarm", 3),
    ("OnHeartbeat", 4),
    ("OnInvDisturbed", 5),
    ("OnLock", 6),
    ("OnMeleeAttacked", 7),
    ("OnOpen", 8),
    ("OnSpellCastAt", 9),
    ("OnUnlock", 11),
    ("OnUsed", 12),
    ("OnUserDefined", 13),
    ("OnDialog", 14),
    ("OnEndDialogue", 15),
    ("OnTrapTriggered", 10),
    ("OnFailToOpen", 16),
];
const TRAP_SCRIPT: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placeable {
    pub object: Object,
    pub party_interact: u32,
    pub pc_level_at_spawn: u8,
    pub loc_name: Loc,
    /// placeables.2da row.
    pub appearance: u32,
    pub description: Loc,
    pub faction: u32,
    /// Lowercased.
    pub conversation: [u8; 16],
    pub ground_pile: u32,
    pub hardness: u8,
    pub locked: u32,
    pub key_name: Vec<u8>,
    pub key_required: u32,
    pub auto_remove_key: u32,
    pub open_lock_dc: u8,
    pub close_lock_dc: u8,
    pub open_lock_diff: u8,
    pub open_lock_diff_mod: u8,
    pub owner_demolitions: u32,
    pub use_tweak_color: u8,
    pub tweak_color: u32,
    pub trap_detect_dc: u8,
    pub trap_flag: u32,
    pub disarm_dc: u8,
    pub trap_disarmable: u32,
    pub trap_detectable: u32,
    pub trap_one_shot: u32,
    pub trap_type: u8,
    /// Script names, in `SCRIPTS` order.
    pub scripts: [Vec<u8>; 17],
    pub fort: u8,
    pub will: u8,
    pub reflex: u8,
    pub has_inventory: u32,
    pub useable: u32,
    pub lockable: u32,
    pub die_when_empty: u32,
    pub open: u32,
    /// Lowercased.
    pub template: [u8; 16],
    /// (float bits): the GIT entry's Bearing, which LoadPlaceables sets (and turns
    /// into the orientation, not modelled).
    pub bearing: u32,
    /// (float bits, w x y z): the orientation SetOrientation keeps, which turns the
    /// placeable's walkmesh when something is tested against it.
    pub orientation_quaternion: [u32; 4],
    /// The ItemList items in repository order: a loaded placeable's are the file's reversed
    /// . AcquireItem's stacking isn't modelled.
    pub inventory: Vec<Item>,
    pub light_on: u32,
    pub light_changed: u32,
    pub body_bag: u8,
    pub is_static: u32,
    /// Set for a placeable made new (not loaded with its saved id): never static.
    pub never_static: u32,
    pub is_body_bag: u32,
    pub is_corpse: u32,
}

impl Placeable {
    /// CSWSPlaceable::CSWSPlaceable for the id asked for: OBJECT_INVALID (a new
    /// placeable, which CGameObjectArray numbers) makes it never static. Its trap can be
    /// detected and disarmed and goes off once, trap type 0xff, its light on.
    pub fn new(id: ObjectId) -> Placeable {
        Placeable {
            object: Object::new(id),
            party_interact: 0,
            pc_level_at_spawn: 0,
            loc_name: Loc::default(),
            appearance: 0,
            description: Loc::default(),
            faction: 0,
            conversation: [0; 16],
            ground_pile: 0,
            hardness: 0,
            locked: 0,
            key_name: Vec::new(),
            key_required: 0,
            auto_remove_key: 0,
            open_lock_dc: 0,
            close_lock_dc: 0,
            open_lock_diff: 1,
            open_lock_diff_mod: 0,
            owner_demolitions: 0,
            use_tweak_color: 0,
            tweak_color: 0,
            trap_detect_dc: 0,
            trap_flag: 0,
            disarm_dc: 0,
            trap_disarmable: 1,
            trap_detectable: 1,
            trap_one_shot: 1,
            trap_type: 0xff,
            scripts: Default::default(),
            fort: 0,
            will: 0,
            reflex: 0,
            has_inventory: 0,
            useable: 0,
            lockable: 0,
            die_when_empty: 0,
            open: 0,
            template: [0; 16],
            bearing: 0,
            orientation_quaternion: [1.0f32, 0.0, 0.0, 0.0].map(f32::to_bits),
            inventory: Vec::new(),
            light_on: 1,
            light_changed: 0,
            body_bag: 0,
            is_static: 0,
            never_static: (id == INVALID) as u32,
            is_body_bag: 0,
            is_corpse: 0,
        }
    }

    /// Whether placeables.2da has a LightColor for the appearance.
    fn has_light(&self, rules: &dyn Rules) -> bool {
        rules::int_found(rules, Table::Placeables, self.appearance as i32, "LightColor")
    }

    /// CSWSPlaceable::GetLightIsOn: 0 unless the appearance has a light, else the
    /// flag.
    pub fn light_is_on(&self, rules: &dyn Rules) -> u32 {
        if self.has_light(rules) { self.light_on } else { 0 }
    }

    /// (sets the light): if it changes and the appearance has a light, the flag
    /// and "changed".
    pub fn set_light(&mut self, on: u32, rules: &dyn Rules) {
        if self.light_on != on && self.has_light(rules) {
            self.light_changed = 1;
            self.light_on = on;
        }
    }

    pub fn set_orientation(&mut self, q: [f32; 4]) {
        self.orientation_quaternion = q.map(f32::to_bits);
        let mut facing = object::ydir(q);
        facing[2] = 0.0;
        self.object.set_orientation(object::normalize(facing).map(f32::to_bits));
    }

    pub fn load<R: Reader + ?Sized>(&mut self, r: &R, s: u32, talk: &dyn Talk, rules: &dyn Rules) -> u32 {
        self.object.tag = object::read_tag(r, s, b"");
        self.template = r.resref(s, b"TemplateResRef", [0; 16]).1.map(|b| b.to_ascii_lowercase());
        self.loc_name = Loc::read(r, s, "LocName", &Loc::default(), talk).1;
        self.auto_remove_key = r.byte(s, "AutoRemoveKey", 0).1 as u32;
        self.faction = r.dword(s, "Faction", 0).1;
        let (found, mut plot) = r.byte(s, "Invulnerable", self.object.plot as u8);
        if !found {
            plot = r.byte(s, "Plot", self.object.plot as u8).1;
        }
        self.object.not_blastable = r.byte(s, "NotBlastable", self.object.not_blastable as u8).1 as u32;
        self.object.min_one_hp = r.byte(s, "Min1HP", self.object.min_one_hp as u8).1 as u32;
        self.party_interact = r.byte(s, "PartyInteract", 0).1 as u32;
        self.open_lock_dc = r.byte(s, "OpenLockDC", 0).1;
        self.open_lock_diff = r.byte(s, "OpenLockDiff", 0).1;
        self.open_lock_diff_mod = r.char(s, "OpenLockDiffMod", 0).1;
        self.key_name = r.text(s, "KeyName", b"").1;
        self.trap_disarmable = r.byte(s, "TrapDisarmable", 0).1 as u32;
        self.trap_detectable = r.byte(s, "TrapDetectable", 0).1 as u32;
        self.disarm_dc = r.byte(s, "DisarmDC", 0).1;
        self.trap_detect_dc = r.byte(s, "TrapDetectDC", 0).1;
        self.owner_demolitions = r.int(s, "OwnerDemolitionsSkill", 0).1;
        self.trap_flag = r.byte(s, "TrapFlag", 0).1 as u32;
        self.trap_one_shot = r.byte(s, "TrapOneShot", 0).1 as u32;
        self.trap_type = r.byte(s, "TrapType", self.trap_type).1;
        self.useable = r.byte(s, "Useable", 0).1 as u32;
        let (found, is_static) = r.byte(s, "Static", 0);
        let mut is_static = is_static as u32;
        if !found {
            is_static = if self.useable == 1 { 0 } else { 1 };
        }
        if self.never_static == 1 {
            is_static = 0;
        }
        self.is_static = is_static;
        if is_static == 1 {
            plot = 1;
        }
        self.object.plot = plot as u32;
        self.appearance = r.dword(s, "Appearance", 0).1;
        self.use_tweak_color = r.byte(s, "UseTweakColor", 0).1;
        self.tweak_color = r.dword(s, "TweakColor", 0).1;
        self.object.max_hp = r.short(s, "HP", 0).1 as i16 as i32 as u32;
        let current = r.short(s, "CurrentHP", 0).1 as i16 as i32;
        self.object.set_current_hp(current);
        self.hardness = r.byte(s, "Hardness", 0).1;
        self.fort = r.byte(s, "Fort", 0).1;
        self.will = r.byte(s, "Will", 0).1;
        self.reflex = r.byte(s, "Ref", 0).1;
        self.lockable = r.byte(s, "Lockable", 0).1 as u32;
        self.locked = r.byte(s, "Locked", 0).1 as u32;
        self.has_inventory = r.byte(s, "HasInventory", 0).1 as u32;
        self.key_required = r.byte(s, "KeyRequired", 0).1 as u32;
        self.close_lock_dc = r.byte(s, "CloseLockDC", 0).1;
        let portrait_id = r.word(s, "PortraitId", 0xffff).1;
        if portrait_id >= 0xfffe {
            self.object.set_portrait(r.resref(s, b"Portrait", [0; 16]).1);
        } else {
            self.object.set_portrait_id(portrait_id, rules);
        }
        self.conversation = r.resref(s, b"Conversation", [0; 16]).1.map(|b| b.to_ascii_lowercase());
        self.body_bag = r.byte(s, "BodyBag", self.body_bag).1;
        self.die_when_empty = r.byte(s, "DieWhenEmpty", 0).1 as u32;
        // GroundPile is read and dropped: the field is always set.
        let _ = r.byte(s, "GroundPile", self.ground_pile as u8);
        self.ground_pile = 1;
        let light = r.byte(s, "LightState", self.light_is_on(rules) as u8).1;
        self.set_light(light as u32, rules);
        self.description = Loc::read(r, s, "Description", &Loc::default(), talk).1;
        for (label, slot) in SCRIPT_ORDER {
            // CResRef::CopyToString: the name as stored, or "".
            self.scripts[slot] = resref_text(&r.resref(s, label.as_bytes(), [0; 16]).1);
            if slot == TRAP_SCRIPT {
                let trap_script = &self.scripts[TRAP_SCRIPT];
                if trap_script.is_empty() || trap_script == b"default" {
                    self.scripts[TRAP_SCRIPT] = rules::string_or(rules, Table::Traps, self.trap_type as i32, "MineScript", b"").0;
                }
            }
        }
        self.is_body_bag = r.byte(s, "IsBodyBag", self.is_body_bag as u8).1 as u32;
        self.is_corpse = r.byte(s, "IsCorpse", self.is_corpse as u8).1 as u32;
        self.pc_level_at_spawn = r.byte(s, "PCLevelAtSpawn", self.pc_level_at_spawn).1;
        let open = r.byte(s, "Open", 0).1;
        self.open = open as u32;
        if open != 0 {
            self.object.set_animation(0x275b);
        } else {
            let (found, animation) = r.int(s, "Animation", 0);
            if found {
                self.object.set_animation(animation);
            } else {
                let (found, state) = r.byte(s, "AnimationState", 0);
                if found {
                    self.object.set_animation(match state {
                        1 => 0x275b,
                        2 => 0x275c,
                        3 => 0x2758,
                        4 => 0x2759,
                        5 => 0x275a,
                        _ => 0x2710,
                    });
                }
            }
        }
        1
    }
}
