//! CSWSTrigger (0x358 bytes): an area's trigger (an area transition, a trap, a script zone).
//! Loaded from a UTT or a GIT "TriggerList" struct by LoadTrigger, its points by
//! LoadTriggerGeometry.

use crate::gff::{Reader, Reads, ResList};
use crate::loc::{Loc, Talk};
use crate::object::{self, ORIENTATION_LABELS, Object, ObjectId, POSITION_LABELS, resref_of_text, resref_text};
use crate::rules::{self, Rules, Table};

/// The scripts in slot order.
pub const SCRIPTS: [&str; 7] = ["ScriptHeartbeat", "ScriptOnEnter", "ScriptOnExit", "ScriptUserDefine", "OnTrapTriggered", "OnDisarm", "OnClick"];

/// The scripts in read order: (label, slot it reads its default from, slot it sets). OnClick's
/// default is ScriptOnEnter's slot (as the game has it).
const SCRIPT_READS: [(&str, usize, usize); 7] = [
    ("ScriptHeartbeat", 0, 0),
    ("ScriptOnEnter", 1, 1),
    ("ScriptOnExit", 2, 2),
    ("ScriptUserDefine", 3, 3),
    ("OnTrapTriggered", 4, 4),
    ("OnDisarm", 5, 5),
    ("OnClick", 1, 6),
];
const TRAP_SCRIPT: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trigger {
    pub object: Object,
    pub loc_name: Loc,
    pub linked_to: Vec<u8>,
    pub linked_to_module: Vec<u8>,
    pub linked_to_flags: u8,
    /// Script names, in `SCRIPTS` order.
    pub scripts: [Vec<u8>; 7],
    pub key_name: Vec<u8>,
    /// Area coordinates (float bits); an element that wasn't a point stays (0, 0, 0).
    pub points: Vec<[u32; 3]>,
    /// Each point's index; None where the game leaves the array's memory as allocated.
    pub indices: Vec<Option<u32>>,
    pub is_transition: u32,
    pub faction: u32,
    pub is_trap: u32,
    pub trap_detectable: u32,
    pub trap_disarmable: u32,
    pub auto_remove_key: u32,
    pub trap_one_shot: u32,
    pub trap_type: u8,
    pub detect_dc_mod: u32,
    pub disarm_dc_mod: u32,
    pub owner_demolitions: u32,
    /// Float bits.
    pub highlight_height: u32,
    pub creator: u32,
    pub cursor: u8,
    pub load_screen_id: u16,
    pub transition_destination: Loc,
    pub set_by_player_party: u32,
    /// Not the game's: what the loader left undone here. SetByPlayerParty from the creator's
    /// party membership, when the struct has a creator but no SetByPlayerParty.
    pub party_check_pending: bool,
    /// Not the game's: an orientation read while points were already loaded, which the game
    /// rotates (not modelled; the GIT's lists load the points after).
    pub rotation_pending: bool,
}

impl Trigger {
    /// CSWSTrigger::CSWSTrigger: every script "default", a trap that can be detected
    /// and disarmed and goes off once, trap type 0xff, no creator, highlight height 0.1
    /// animation 0x2711.
    pub fn new(id: ObjectId) -> Trigger {
        Trigger {
            object: Object { animation: 0x2711, ..Object::new(id) },
            loc_name: Loc::default(),
            linked_to: Vec::new(),
            linked_to_module: Vec::new(),
            linked_to_flags: 0,
            scripts: std::array::from_fn(|_| b"default".to_vec()),
            key_name: Vec::new(),
            points: Vec::new(),
            indices: Vec::new(),
            is_transition: 0,
            faction: 0,
            is_trap: 0,
            trap_detectable: 1,
            trap_disarmable: 1,
            auto_remove_key: 0,
            trap_one_shot: 1,
            trap_type: 0xff,
            detect_dc_mod: 0,
            disarm_dc_mod: 0,
            owner_demolitions: 0,
            highlight_height: 0.1f32.to_bits(),
            creator: 0x7f00_0000,
            cursor: 0,
            load_screen_id: 0,
            transition_destination: Loc::default(),
            set_by_player_party: 0,
            party_check_pending: false,
            rotation_pending: false,
        }
    }

    pub fn load<R: Reader + ?Sized>(&mut self, r: &R, s: u32, talk: &dyn Talk, rules: &dyn Rules) -> u32 {
        let (_, portrait_id) = r.word(s, "PortraitId", 0xffff);
        if portrait_id >= 0xfffe {
            self.object.set_portrait(r.resref(s, b"Portrait", [0; 16]).1);
        } else {
            self.object.set_portrait_id(portrait_id, rules);
        }
        // : the creator, and whether it is the player or a party member.
        self.creator = r.dword(s, "CreatorId", 0x7f00_0000).1;
        let by_party_known = self.creator == 0x7f00_0000;
        if by_party_known {
            self.set_by_player_party = 0;
        }
        for (label, from, to) in SCRIPT_READS {
            // CResRef(GetScript(from)) as the default; the name as read (CopyToString).
            let default = resref_of_text(&self.scripts[from]);
            self.scripts[to] = resref_text(&r.resref(s, label.as_bytes(), default).1);
        }
        self.trap_type = r.byte(s, "TrapType", self.trap_type).1;
        let trap_script = &self.scripts[TRAP_SCRIPT];
        if trap_script.is_empty() || trap_script == b"default" {
            self.scripts[TRAP_SCRIPT] = rules::string_or(rules, Table::Traps, self.trap_type as i32, "TrapScript", b"").0;
        }
        self.trap_one_shot = r.byte(s, "TrapOneShot", self.trap_one_shot as u8).1 as u32;
        let (found, linked) = r.text(s, "LinkedTo", b"");
        if found {
            self.linked_to = linked;
        }
        self.linked_to_flags = r.byte(s, "LinkedToFlags", 0).1;
        let (found, module) = r.resref(s, b"LinkedToModule", [0; 16]);
        if found != 0 {
            self.linked_to_module = resref_text(&module.map(|b| b.to_ascii_lowercase()));
        }
        let (found, v) = r.byte(s, "AutoRemoveKey", 0);
        if found {
            self.auto_remove_key = v as u32;
        }
        let (found, tag) = r.text(s, "Tag", b"");
        if found {
            self.object.tag = tag.to_ascii_lowercase();
        }
        self.loc_name = Loc::read(r, s, "LocalizedName", &Loc::default(), talk).1;
        let (found, v) = r.dword(s, "Faction", 0);
        if found {
            self.faction = v;
        }
        self.key_name = r.text(s, "KeyName", b"").1;
        self.trap_disarmable = r.byte(s, "TrapDisarmable", 0).1 as u32;
        self.trap_detectable = r.byte(s, "TrapDetectable", 0).1 as u32;
        self.owner_demolitions = r.int(s, "OwnerDemolitionsSkill", 0).1;
        let trap = self.trap_type as i32;
        if let Some(v) = rules::int_value(rules, Table::Traps, trap, "DisarmDCMod") {
            self.disarm_dc_mod = v as u32;
        }
        if let Some(v) = rules::int_value(rules, Table::Traps, trap, "DetectDCMod") {
            self.detect_dc_mod = v as u32;
        }
        self.cursor = r.byte(s, "Cursor", 0).1;
        // Portrait again, whatever PortraitId said.
        self.object.set_portrait(r.resref(s, b"Portrait", [0; 16]).1);
        let current = self.transition_destination.clone();
        self.transition_destination = Loc::read(r, s, "TransitionDestination", &current, talk).1;
        let (found, kind) = r.int(s, "Type", 0);
        if found {
            if kind == 1 {
                self.is_transition = 1;
                self.cursor = 1;
            } else if kind == 2 {
                self.is_trap = 1;
                self.cursor = 0;
            }
        }
        let height = r.float(s, "HighlightHeight", 0.1f32.to_bits()).1;
        if f32::from_bits(height) > 0.0 {
            self.highlight_height = height;
        }
        let mut position_found = false;
        let position = POSITION_LABELS.map(|l| {
            let (f, v) = r.float(s, l, 0);
            position_found = f;
            v
        });
        let mut orientation_found = false;
        let orientation = object::unit(ORIENTATION_LABELS.map(|l| {
            let (f, v) = r.float(s, l, 0);
            orientation_found = f;
            v
        }));
        if orientation_found && !self.points.is_empty() {
            self.rotation_pending = true;
        }
        if position_found {
            self.object.set_position(position, false);
        }
        if orientation_found {
            self.object.set_orientation(orientation);
        }
        if let Some(list) = r.list(s, b"Geometry") {
            self.load_geometry(r, &list);
        }
        self.load_screen_id = r.word(s, "LoadScreenID", 0).1;
        let (found, v) = r.byte(s, "SetByPlayerParty", self.set_by_player_party as u8);
        if found || by_party_known {
            self.set_by_player_party = v as u32;
        } else {
            self.party_check_pending = true;
        }
        1
    }

    pub fn load_geometry<R: Reader + ?Sized>(&mut self, r: &R, list: &ResList) {
        let count = r.list_count(list) as usize;
        let position = self.object.position();
        self.points = vec![[0; 3]; count];
        self.indices = vec![None; count];
        for i in 0..count {
            let Some(e) = r.list_element(list, i as u32) else { continue };
            if r.element_type(e) != 3 {
                continue;
            }
            let point = ["PointX", "PointY", "PointZ"].map(|l| f32::from_bits(r.float(e, l, 0).1));
            self.points[i] = std::array::from_fn(|k| ((position[k] as f64 + point[k] as f64) as f32).to_bits());
            self.indices[i] = Some(i as u32);
        }
    }
}
