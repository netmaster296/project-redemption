//! **The tutorial asks** are (the pop-up kept for the
//! frame when the options and the tutorial box allow it; a 1 swallows the callback's action).
//! The kinds: 0 a feat attack, 1 a grenade, 3 a friendly power and 4 a hostile one (by whether
//! spells.2da's FORCEHOSTILE cell is there), 0x22 the first attack, 0x23 an attack in a round.

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;
/// The Force classes looks for, in the order it compares them.
pub const FORCE_CLASSES: [u8; 9] = [3, 4, 5, 0xb, 0xc, 0xd, 0x10, 0xe, 0xf];
/// The spells casts as class slot 0 whatever the classes (Wookiee Rage, the droid
/// feats').
pub const SLOTLESS: [u32; 5] = [0x10f, 0x110, 0x111, 0x10d, 0xc9];
/// The race sends a device use for.
pub const DROID_RACE: u16 = 5;

/// What the callbacks ask of the game, one method per call (the fields read have `&self`).
pub trait CallHost {
    // ---- fields read
    /// An object's +4 (its id).
    fn id_of(&self, object: u32) -> u32;
    /// The client creature's stats.
    fn client_stats(&self, creature: u32) -> u32;
    /// The client stats' race.
    fn race(&self, stats: u32) -> u16;
    fn position(&self, object: u32) -> [f32; 3];
    /// The player character's (the party follows it into combat).
    fn party_combat(&self, creature: u32) -> u32;
    /// The party's +0 (its count).
    fn party_count(&self, party: u32) -> i32;
    /// A server item's base item's ItemType.
    fn base_item_type(&self, base: u32) -> u8;

    // ---- calls
    /// on `this`.
    fn form_select(&mut self, this: u32, form: u32, flag: u32);
    /// CClientExoApp::GetSWCMessage: 0 for none.
    fn message(&mut self) -> u32;
    /// CSWCCreatureStats::GetClass(slot).
    fn get_class(&mut self, stats: u32, slot: u8) -> u8;
    fn force_hostile(&mut self, spell: u32) -> bool;
    /// on the client app: 1 when the tutorial pop-up takes it.
    fn tutorial(&mut self, kind: u8, a: u32, b: u32, c: u32) -> u32;
    /// on `this`: the cast's send.
    fn cast_send(&mut self, this: u32, spell: u32, target: u32, location: [f32; 3], slot: u8);
    /// on the message: 6/9.
    fn device_send(&mut self, message: u32, item: u32, target: u32, location: [f32; 3]);
    /// CSWCCreature::SetCombatMode(on).
    fn set_combat_mode(&mut self, creature: u32, on: u32);
    /// CSWRules::GetFeat: 0 for none.
    fn get_feat(&mut self, feat: u16) -> u32;
    /// on the message: 6/2.
    fn attack_message(&mut self, message: u32, target: u32, feat: u16);
    fn use_item_send(&mut self, player: u32, item: u32, target: u32, location: [f32; 3]);
    /// CServerExoApp::GetItemByGameObjectID.
    fn item_by_id(&mut self, id: u32) -> u32;
    /// CSWItem::GetBaseItem.
    fn item_base(&mut self, item: u32) -> u32;
    fn combat_timer(&mut self) -> u32;
    fn set_combat_timer(&mut self, value: u32);
    /// CClientExoApp::GetSWParty.
    fn party(&mut self) -> u32;
    /// CSWParty::GetCharacter(i).
    fn party_character(&mut self, party: u32, i: i32) -> u32;
}

/// on `this`: the form (0x102-0x10c, the spell bit off) goes to
/// else, with a message object, the player's first class slot of a Force class
/// (each slot's GetClass asked against the classes in turn); Wookiee Rage's and the droid feats'
/// spells cast as slot 0; with a Force class the cast waits on tutorial 4 (FORCEHOSTILE there) or
/// 3, then goes as that slot; without one a droid (race 5) uses the device (6/9 at the object's
/// position).
pub fn cast(h: &mut impl CallHost, this: u32, id: u32, player: u32) {
    let spell = id & 0xdfff_ffff;
    if (0x102..=0x10c).contains(&spell) {
        h.form_select(this, spell, 0);
        return;
    }
    let message = h.message();
    if message == 0 {
        return;
    }
    let stats = h.client_stats(player);
    let mut slot: u8 = 0;
    'slots: while slot < 2 {
        for class in FORCE_CLASSES {
            if h.get_class(stats, slot) == class {
                break 'slots;
            }
        }
        slot = slot.wrapping_add(1);
    }
    if SLOTLESS.contains(&spell) {
        let target = h.id_of(this);
        h.cast_send(this, spell, target, [0.0; 3], 0);
    } else if slot < 2 {
        let mut go = true;
        if h.force_hostile(spell) {
            let a = h.id_of(this);
            if h.tutorial(4, a, u32::from(slot), spell) != 0 {
                go = false;
            }
        } else {
            let a = h.id_of(this);
            if h.tutorial(3, a, u32::from(slot), spell) != 0 {
                go = false;
            }
        }
        if go {
            let target = h.id_of(this);
            h.cast_send(this, spell, target, [0.0; 3], slot);
        }
    } else if h.race(stats) == DROID_RACE {
        let target = h.id_of(this);
        let at = h.position(this);
        h.device_send(message, spell, target, at);
    }
}

pub fn hostile_cast(h: &mut impl CallHost, this: u32, id: u32, player: u32) {
    if player != 0 {
        h.set_combat_mode(player, 1);
    }
    cast(h, this, id, player);
}

/// : the feat (the id without 0x10000000, as a WORD) when CSWRules has it
/// and tutorial 0 (the object's id, OBJECT_INVALID, the feat) doesn't take it:.
pub fn feat_attack(h: &mut impl CallHost, this: u32, id: u32, player: u32) {
    let feat = (id & 0xefff_ffff) as u16;
    if h.get_feat(feat) == 0 {
        return;
    }
    let a = h.id_of(this);
    if h.tutorial(0, a, INVALID, u32::from(feat)) == 0 {
        attack_send(h, this, feat, player);
    }
}

/// : 6/2 at the object with the feat (with a message object), then
/// combat mode on the player character.
pub fn attack_send(h: &mut impl CallHost, this: u32, feat: u16, player: u32) {
    let message = h.message();
    if message != 0 {
        let target = h.id_of(this);
        h.attack_message(message, target, feat);
    }
    if player != 0 {
        h.set_combat_mode(player, 1);
    }
}

/// : the item used on the object through
/// on the player character: at (0, 0, 0) when the object is the player character
/// (their ids match), else at the object's position.
pub fn use_item(h: &mut impl CallHost, this: u32, id: u32, player: u32) {
    let target = h.id_of(this);
    let item = id & 0xbfff_ffff;
    let location = if h.id_of(player) == target { [0.0; 3] } else { h.position(this) };
    h.use_item_send(player, item, target, location);
}

/// : a grenade (ItemType 6, or 0x31 asked of a second GetBaseItem) waits on
/// tutorial 1 (the object's id, the player's, the item); else, or when the tutorial doesn't take
/// it,.
pub fn throw(h: &mut impl CallHost, this: u32, id: u32, player: u32) {
    let item = h.item_by_id(id);
    let mut go = true;
    if item != 0 {
        let base = h.item_base(item);
        let grenade = if h.base_item_type(base) == 6 {
            true
        } else {
            let base = h.item_base(item);
            h.base_item_type(base) == 0x31
        };
        if grenade {
            let (a, b) = (h.id_of(this), h.id_of(player));
            if h.tutorial(1, a, b, id) != 0 {
                go = false;
            }
        }
    }
    if go {
        throw_send(h, this, id, player);
    }
}

pub fn throw_send(h: &mut impl CallHost, this: u32, id: u32, player: u32) {
    if player != 0 {
        h.set_combat_mode(player, 1);
    }
    use_item(h, this, id, player);
}

/// : with the cool-down running tutorial 0x23, then tutorial 0x22 (the
/// player's id, the object's, 0); a 1 from either ends it. Else combat mode on the player character
/// and, with its, on every other party member (GetSWParty and GetCharacter each time), the
/// cool-down set to 3000, and 6/2 at the object with no feat (the message object is not checked).
pub fn attack(h: &mut impl CallHost, this: u32, _id: u32, player: u32) {
    if h.combat_timer() != 0 {
        let (a, b) = (h.id_of(player), h.id_of(this));
        if h.tutorial(0x23, a, b, 0) != 0 {
            return;
        }
    }
    let (a, b) = (h.id_of(player), h.id_of(this));
    if h.tutorial(0x22, a, b, 0) != 0 {
        return;
    }
    if player != 0 {
        h.set_combat_mode(player, 1);
        if h.party_combat(player) != 0 {
            let party = h.party();
            let n = h.party_count(party);
            let mut i = 1;
            while i < n {
                let party = h.party();
                let c = h.party_character(party, i);
                h.set_combat_mode(c, 1);
                i += 1;
            }
        }
        h.set_combat_timer(3000);
    }
    let target = h.id_of(this);
    let message = h.message();
    h.attack_message(message, target, 0);
}

/// The callback at an entry's run: None for one this module does
/// not hold.
pub fn run(h: &mut impl CallHost, code: u32, this: u32, id: u32, player: u32) -> Option<()> {
    match code {
        0x0077_91a0 => cast(h, this, id, player),
        0x0077_94e0 => hostile_cast(h, this, id, player),
        0x0077_b0c0 => feat_attack(h, this, id, player),
        0x0077_cc80 => use_item(h, this, id, player),
        0x0077_cd00 => throw(h, this, id, player),
        0x0077_ce00 => attack(h, this, id, player),
        _ => return None,
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct T {
        log: Vec<String>,
        message: u32,
        classes: [u8; 2],
        race: u16,
        hostile: bool,
        tutorials: Vec<u8>,
        feat: u32,
        item_type: u8,
        timer: u32,
        party_combat: u32,
        party: i32,
    }

    impl CallHost for T {
        fn id_of(&self, o: u32) -> u32 {
            o + 0x100
        }
        fn client_stats(&self, _: u32) -> u32 {
            0x310
        }
        fn race(&self, _: u32) -> u16 {
            self.race
        }
        fn position(&self, _: u32) -> [f32; 3] {
            [1.0, 2.0, 3.0]
        }
        fn party_combat(&self, _: u32) -> u32 {
            self.party_combat
        }
        fn party_count(&self, _: u32) -> i32 {
            self.party
        }
        fn base_item_type(&self, _: u32) -> u8 {
            self.item_type
        }
        fn form_select(&mut self, this: u32, form: u32, flag: u32) {
            self.log.push(format!("{this:#x} {form:#x} {flag}"));
        }
        fn message(&mut self) -> u32 {
            self.log.push("GetSWCMessage".into());
            self.message
        }
        fn get_class(&mut self, _: u32, slot: u8) -> u8 {
            self.log.push(format!("GetClass {slot}"));
            self.classes[slot as usize]
        }
        fn force_hostile(&mut self, spell: u32) -> bool {
            self.log.push(format!("FORCEHOSTILE {spell:#x}"));
            self.hostile
        }
        fn tutorial(&mut self, kind: u8, a: u32, b: u32, c: u32) -> u32 {
            self.log.push(format!("tutorial {kind:#x} {a:#x} {b:#x} {c:#x}"));
            u32::from(self.tutorials.contains(&kind))
        }
        fn cast_send(&mut self, this: u32, spell: u32, target: u32, location: [f32; 3], slot: u8) {
            self.log.push(format!("{this:#x} {spell:#x} {target:#x} {location:?} {slot}"));
        }
        fn device_send(&mut self, _: u32, item: u32, target: u32, location: [f32; 3]) {
            self.log.push(format!("{item:#x} {target:#x} {location:?}"));
        }
        fn set_combat_mode(&mut self, c: u32, on: u32) {
            self.log.push(format!("SetCombatMode {c:#x} {on}"));
        }
        fn get_feat(&mut self, feat: u16) -> u32 {
            self.log.push(format!("GetFeat {feat:#x}"));
            self.feat
        }
        fn attack_message(&mut self, _: u32, target: u32, feat: u16) {
            self.log.push(format!("{target:#x} {feat:#x}"));
        }
        fn use_item_send(&mut self, player: u32, item: u32, target: u32, location: [f32; 3]) {
            self.log.push(format!("{player:#x} {item:#x} {target:#x} {location:?}"));
        }
        fn item_by_id(&mut self, id: u32) -> u32 {
            self.log.push(format!("GetItemByGameObjectID {id:#x}"));
            0x77
        }
        fn item_base(&mut self, _: u32) -> u32 {
            self.log.push("GetBaseItem".into());
            0x88
        }
        fn combat_timer(&mut self) -> u32 {
            self.log.push("internal".into());
            self.timer
        }
        fn set_combat_timer(&mut self, v: u32) {
            self.log.push(format!("{v}"));
        }
        fn party(&mut self) -> u32 {
            self.log.push("GetSWParty".into());
            0x99
        }
        fn party_character(&mut self, _: u32, i: i32) -> u32 {
            self.log.push(format!("GetCharacter {i}"));
            0x200 + i as u32
        }
    }

    /// : the form, the class slot search, the slotless
    /// spells, the tutorials by FORCEHOSTILE, the droid's device.
    #[test]
    fn a_power_cast() {
        let mut h = T::default();
        cast(&mut h, 5, 0x2000_0105, 6);
        assert_eq!(h.log, ["0x5 0x105 0"]);
        // A Jedi Guardian (3) in slot 1, a soldier (0) in slot 0: nine asks of slot 0, one of slot 1.
        let mut h = T { message: 1, classes: [0, 3], hostile: true, ..Default::default() };
        cast(&mut h, 5, 0x2000_0010, 6);
        assert_eq!(h.log.iter().filter(|l| *l == "GetClass 0").count(), 9);
        assert_eq!(&h.log[10..], ["GetClass 1", "FORCEHOSTILE 0x10", "tutorial 0x4 0x105 0x1 0x10", "0x5 0x10 0x105 [0.0, 0.0, 0.0] 1"]);
        // The tutorial takes it.
        let mut h = T { message: 1, classes: [0xf, 0], tutorials: vec![3], ..Default::default() };
        cast(&mut h, 5, 0x10, 6);
        assert_eq!(h.log.last().unwrap(), "tutorial 0x3 0x105 0x0 0x10");
        // Wookiee Rage: slot 0 without a tutorial.
        let mut h = T { message: 1, classes: [0, 0], ..Default::default() };
        cast(&mut h, 5, 0x2000_0110, 6);
        assert_eq!(h.log.last().unwrap(), "0x5 0x110 0x105 [0.0, 0.0, 0.0] 0");
        // A droid: the device at the object's position.
        let mut h = T { message: 1, race: 5, ..Default::default() };
        cast(&mut h, 5, 0x2000_0040, 6);
        assert_eq!(h.log.last().unwrap(), "0x40 0x105 [1.0, 2.0, 3.0]");
        // No message object: nothing after the ask.
        let mut h = T::default();
        hostile_cast(&mut h, 5, 0x40, 6);
        assert_eq!(h.log, ["SetCombatMode 0x6 1", "GetSWCMessage"]);
    }

    #[test]
    fn a_feat_attack() {
        let mut h = T { feat: 1, message: 1, ..Default::default() };
        feat_attack(&mut h, 5, 0x1000_0035, 6);
        assert_eq!(h.log, ["GetFeat 0x35", "tutorial 0x0 0x105 0x7f000000 0x35", "GetSWCMessage", "0x105 0x35", "SetCombatMode 0x6 1"]);
        let mut h = T { feat: 1, tutorials: vec![0], ..Default::default() };
        feat_attack(&mut h, 5, 0x1000_0035, 6);
        assert_eq!(h.log.len(), 2);
        let mut h = T::default();
        feat_attack(&mut h, 5, 0x1000_0035, 6);
        assert_eq!(h.log, ["GetFeat 0x35"]);
    }

    /// / / : the grenade's tutorial, combat mode, the use at
    /// the object's position (or none on the player character).
    #[test]
    fn a_grenade_and_an_item() {
        let mut h = T { item_type: 0x31, ..Default::default() };
        throw(&mut h, 5, 0x4000_0010, 6);
        assert_eq!(h.log, ["GetItemByGameObjectID 0x40000010", "GetBaseItem", "GetBaseItem", "tutorial 0x1 0x105 0x106 0x40000010", "SetCombatMode 0x6 1", "0x6 0x10 0x105 [1.0, 2.0, 3.0]"]);
        let mut h = T { item_type: 6, tutorials: vec![1], ..Default::default() };
        throw(&mut h, 5, 0x4000_0010, 6);
        assert_eq!(h.log.last().unwrap(), "tutorial 0x1 0x105 0x106 0x40000010");
        let mut h = T::default();
        use_item(&mut h, 6, 0x4000_0010, 6);
        assert_eq!(h.log, ["0x6 0x10 0x106 [0.0, 0.0, 0.0]"]);
    }

    /// : the two tutorials, the party into combat, the cool-down, 6/2 with no feat.
    #[test]
    fn the_attack() {
        let mut h = T { timer: 5, party_combat: 1, party: 3, ..Default::default() };
        attack(&mut h, 5, 0x3eb, 6);
        assert_eq!(
            h.log,
            [
                "internal",
                "tutorial 0x23 0x106 0x105 0x0",
                "tutorial 0x22 0x106 0x105 0x0",
                "SetCombatMode 0x6 1",
                "GetSWParty",
                "GetSWParty",
                "GetCharacter 1",
                "SetCombatMode 0x201 1",
                "GetSWParty",
                "GetCharacter 2",
                "SetCombatMode 0x202 1",
                "3000",
                "GetSWCMessage",
                "0x105 0x0",
            ]
        );
        let mut h = T { tutorials: vec![0x22], ..Default::default() };
        attack(&mut h, 5, 0x3eb, 6);
        assert_eq!(h.log, ["internal", "tutorial 0x22 0x106 0x105 0x0"]);
        let mut h = T { timer: 1, tutorials: vec![0x23], ..Default::default() };
        attack(&mut h, 5, 0x3eb, 6);
        assert_eq!(h.log.len(), 2);
    }
}
