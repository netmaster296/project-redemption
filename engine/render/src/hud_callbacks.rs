use tsl_net::toserver::client as send;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// The seconds the main interface's is set to with the message
/// strref in. the game's HUD never reads either field back (every other reference to
/// them in the engine is one of these writes), so the notice is a record, not something shown.
pub const NOTICE_SECONDS: f32 = 4.0;

/// One thing a callback does.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// : a global number (stored as a byte).
    SetGlobal { name: &'static str, value: i8 },
    /// : the script run on the object.
    RunScript { name: &'static str, object: u32 },
    Notice(i32),
    Tutorial(u8),
    /// The server creature's stats (the AI state, a WORD).
    SetAiState(u16),
    SetForm(i32),
    /// A message to the server (the writers are tsl-net's `toserver::client`).
    Send(Vec<u8>),
    /// CSWSObject::ClearAllActions(1) on the server object.
    ClearActions(u32),
    /// CSWSObject::SetOrientation(direction) on the server object.
    Orient { object: u32, direction: [f32; 3] },
    /// CGuiInGame::SetGlobalDialogState(state).
    DialogState(u32),
    /// = :
    /// 6/9 with the location given.
    UseItem { item: u32, target: u32, location: [f32; 3] },
    /// on `this`: the entry's own use (the location is zero when the
    /// player is the entry's creature, else the creature's position).
    UseItemEntry { item: u32, target: u32 },
    /// CSWCItem::PowerItem(powered, 1, sound, 0) on the item in the slot (0x10 right, 0x20 left).
    PowerItem { slot: u32, powered: u32, sound: u32 },
    /// : the party screen (0 the party button, 1 the stealth button), when the
    /// screen's own gates let it open (else GUI sound 2).
    PartyScreen(u32),
    /// CSWPartyTable::SetSoloMode(on, 1).
    SoloMode(bool),
    Prompt(Prompt),
}

// ---------------------------------------------------------------------------------------------
// Implant Switching
// ---------------------------------------------------------------------------------------------

/// The globals reads and writes.
pub const IMPLANT_CURRENT: &str = "CANDEROUS_CUR_IMPLANT";
pub const IMPLANT_PREVIOUS: &str = "CANDEROUS_P_IMPLANT";

/// choice by entry id: (implant number, message strref). 0x408 1 / 0xbd36, 0x409
/// 2 / 0xbd37, 0x40a 3 / 0xbd38, 0x40b 4 / 0xbd39; any other id -1 (0xff as a signed char).
pub fn implant_of(id: u32) -> Option<(i8, i32)> {
    match id {
        0x408 => Some((1, 0xbd36)),
        0x409 => Some((2, 0xbd37)),
        0x40a => Some((3, 0xbd38)),
        0x40b => Some((4, 0xbd39)),
        _ => None,
    }
}

pub const IMPLANT_ENTRY_POINTS: [(u32, u32); 4] = [(0x77a470, 0x408), (0x77a490, 0x409), (0x77a4b0, 0x40b), (0x77a4d0, 0x40a)];

/// on the creature `creature` (the server creature's id): CANDEROUS_P_IMPLANT is
/// set to what CANDEROUS_CUR_IMPLANT held (read as a signed char, 0 when unset) whatever the id
/// is; then, for an id of an implant, the current one is set to its number, the script
/// `a_swapimplant` runs on the server creature, and the message is noted for 4.0 s.
pub fn implant_swap(id: u32, current: i8, creature: u32) -> Vec<Effect> {
    let mut out = vec![Effect::SetGlobal { name: IMPLANT_PREVIOUS, value: current }];
    if let Some((number, message)) = implant_of(id) {
        out.push(Effect::SetGlobal { name: IMPLANT_CURRENT, value: number });
        out.push(Effect::RunScript { name: "a_swapimplant", object: creature });
        out.push(Effect::Notice(message));
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The AI behaviour and the forms
// ---------------------------------------------------------------------------------------------

pub fn ai_script_select(id: u32, has_stats: bool, jedi: bool) -> Vec<Effect> {
    if !has_stats {
        return Vec::new();
    }
    let (state, message, tutorial) = match id {
        0x410 => (Some(9), 0x1e33c, 0x3d),
        0x412 => (Some(0xb), 0x1e33e, 0x3f),
        0x413 => (Some(0xc), 0x1e33f, 0x40),
        0x414 if jedi => (Some(0xd), 0x1ec3e, 0x41),
        0x414 => (Some(0xd), 0x1ec66, 0x42),
        _ => (None, -1, 0xff),
    };
    let mut out: Vec<Effect> = state.into_iter().map(Effect::SetAiState).collect();
    out.push(Effect::Tutorial(tutorial));
    out.push(Effect::Notice(message));
    out
}

/// CSWGuiScriptSelect's constructor puts the AI state back to 9 when it is outside
/// 9, 0xb, 0xc and 0xd: the value to write, if any.
pub fn ai_state_fix(state: u16) -> Option<u16> {
    (!matches!(state, 9 | 0xb | 0xc | 0xd)).then_some(9)
}

pub fn form_select(form: i32, has_server_creature: bool) -> Vec<Effect> {
    if !has_server_creature {
        return Vec::new();
    }
    let message = if (0x102..=0x10c).contains(&form) { 0x1e4c2 + (form - 0x102) } else { -1 };
    let mut out = vec![Effect::SetForm(form)];
    if message > 0 {
        out.push(Effect::Notice(message));
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Swap weapons, the saber and the talk callback
// ---------------------------------------------------------------------------------------------

pub const SWAP_COOLDOWN: i32 = 1000;

pub fn swap_weapons(cooldown: &mut i32, restricted: bool, creature: u32, direction: i32) -> Vec<Effect> {
    if *cooldown >= 1 || restricted {
        return Vec::new();
    }
    *cooldown = SWAP_COOLDOWN;
    vec![Effect::Send(send::input_26(creature, u32::from(direction == -1)))]
}

/// (`this` the creature, SetLightsaberPowered's client
/// half): nothing for override 0; else PowerItem(powered, 1, sound, 0) on the item in the right
/// hand (slot 0x10) and then the left (0x20), each when there is one.
pub fn saber_power(override_: u32, powered: u32, sound: u32, right: bool, left: bool) -> Vec<Effect> {
    if override_ == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (slot, there) in [(0x10, right), (0x20, left)] {
        if there {
            out.push(Effect::PowerItem { slot, powered, sound });
        }
    }
    out
}

/// What asks of the world.
#[derive(Clone, Copy, Debug)]
pub struct TalkIn {
    pub gui_ready: bool,
    /// The object has a server object.
    pub server_object: bool,
    /// Party character 0's position, when there is one.
    pub player: Option<[f32; 3]>,
    pub can_turn: bool,
    pub object: u32,
    pub position: [f32; 3],
}

/// (an entry's talk callback, `this` the object to talk to): when the GUI is ready
/// and the object has a server object: ClearAllActions(1) on it, the object turned to face
/// party character 0 (SetOrientation of player - object, each part rounded to a float), 6/8 for
/// the object, and the
/// global dialog state 1.
pub fn talk_callback(i: &TalkIn) -> Vec<Effect> {
    if !i.gui_ready || !i.server_object {
        return Vec::new();
    }
    let mut out = vec![Effect::ClearActions(i.object)];
    if let Some(p) = i.player
        && i.can_turn
    {
        out.push(Effect::Orient { object: i.object, direction: [p[0] - i.position[0], p[1] - i.position[1], p[2] - i.position[2]] });
    }
    out.extend(send::talk(i.object, false).map(Effect::Send));
    out.push(Effect::DialogState(1));
    out
}

// ---------------------------------------------------------------------------------------------
// The medical choice
// ---------------------------------------------------------------------------------------------

/// CSWGuiMainInterface's "use this item on a party member" prompt: (up), (the
/// party slot chosen, -1 none), (the item).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub on: bool,
    pub member: i32,
    pub item: u32,
}

impl Default for Prompt {
    fn default() -> Self {
        Prompt { on: false, member: -1, item: 0 }
    }
}

/// Whose server creature (CanUseItem, strict) is asked on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// `this`: the entry's creature (the leader).
    This,
    /// Party slot n.
    Slot(usize),
}

/// What reads.
pub struct MedicalIn<'a> {
    /// : set only while the gamepad's action menu runs an entry (0 on the PC).
    pub gamepad: bool,
    /// The client party's count (CSWParty +0).
    pub party_count: usize,
    /// The item's base item type, None when the item isn't there.
    pub base_type: &'a dyn Fn(u32) -> Option<i32>,
    /// on the creature (the gamepad branch asks (item, 1, 1): the same
    /// code, the middle argument is unused).
    pub can_use: &'a dyn Fn(Who, u32) -> bool,
    /// The party character in a slot: (id, position).
    pub character: &'a dyn Fn(usize) -> Option<(u32, [f32; 3])>,
    /// `this`: the leader's id and position.
    pub this: (u32, [f32; 3]),
}

/// (`this` the leader; `item` the entry's id: the item | 0x40000000 is
/// taken off). Out of the gamepad's menu:
/// - otherwise the item is used on `this` when slot 0 (or the chosen one) may use it, and the
/// prompt is left as it is.
///
/// On the gamepad: used when `this` may use it.
pub fn medical_choice(p: &mut Prompt, w: &MedicalIn, item: u32, target: u32) -> Vec<Effect> {
    let item = item & 0xbfff_ffff;
    let mut out = Vec::new();
    if w.gamepad {
        if (w.base_type)(item).is_some() && (w.can_use)(Who::This, item) {
            out.push(Effect::UseItemEntry { item, target });
        }
        return out;
    }
    let chosen = p.member;
    if w.party_count != 1 {
        let base = (w.base_type)(item);
        if base != Some(0x2f) {
            if !p.on {
                if base == Some(0x14) {
                    out.push(Effect::UseItem { item, target: w.this.0, location: w.this.1 });
                } else {
                    p.item = item;
                    p.on = true;
                }
            } else {
                if chosen == -1 {
                    return out;
                }
                let who = usize::try_from(chosen).ok().and_then(|s| (w.character)(s).map(|c| (s, c)));
                let Some((slot, (id, at))) = who else { return out };
                p.on = false;
                if (w.can_use)(Who::Slot(slot), item) {
                    out.push(Effect::UseItem { item, target: id, location: at });
                }
            }
            p.member = -1;
            return out;
        }
    }
    let who = if chosen == -1 { Who::Slot(0) } else { Who::Slot(chosen.max(0) as usize) };
    if (w.can_use)(who, item) {
        out.push(Effect::UseItem { item, target: w.this.0, location: w.this.1 });
    }
    out
}

/// What a party button's click does.
#[derive(Clone, Debug, PartialEq)]
pub enum ButtonClick {
    /// The button wasn't pressed, or the party has no such character.
    Nothing,
    /// The prompt is up and party character 0 is gone: the prompt is put down.
    PromptCleared,
    /// The prompt is up: slot chosen, run with the remembered item (its effects).
    Chose(i32, Vec<Effect>),
    /// Button 1 with the leader able to level up: = 1 and (the
    /// level up button).
    LevelUp,
    Character,
    /// Button 2 or 3 with a living character in the slot: CClientExoApp::ChangeCharacter(slot, 1).
    ChangeCharacter(usize),
}

/// What reads of the party.
pub struct ButtonIn<'a> {
    pub pressed: bool,
    pub number: i32,
    pub party_count: usize,
    /// Party character 0 exists, with a server creature: CanLevelUp of its stats.
    pub leader: Option<bool>,
    /// The slot's character has a server creature, and is not (a party member with 0 or fewer
    /// hit points): ChangeCharacter's gate.
    pub can_take: &'a dyn Fn(usize) -> bool,
    /// The medical choice's reads.
    pub medical: &'a MedicalIn<'a>,
}

pub fn party_button(p: &mut Prompt, b: &ButtonIn) -> ButtonClick {
    if !b.pressed {
        return ButtonClick::Nothing;
    }
    if p.on {
        let mut slot = b.number - 1;
        if slot == 2 && b.party_count != 3 {
            slot = 1;
        }
        p.member = slot;
        if b.leader.is_none() {
            *p = Prompt { on: false, member: -1, ..*p };
            return ButtonClick::PromptCleared;
        }
        let effects = medical_choice(p, b.medical, p.item | 0x4000_0000, 0);
        return ButtonClick::Chose(slot, effects);
    }
    if b.number == 1 {
        return match b.leader {
            Some(true) => ButtonClick::LevelUp,
            Some(false) => ButtonClick::Character,
            None => ButtonClick::Nothing,
        };
    }
    if b.number - 1 < 3 {
        let mut slot = b.number - 1;
        if b.party_count < 3 {
            slot = 1;
        }
        if slot >= 0 && (b.can_take)(slot as usize) {
            return ButtonClick::ChangeCharacter(slot as usize);
        }
    }
    ButtonClick::Nothing
}

/// (the mouse resting on a party button while the prompt is up): = the
/// button's number - 1.
pub fn prompt_hover(p: &mut Prompt, number: Option<i32>) {
    if p.on
        && let Some(n) = number
    {
        p.member = n - 1;
    }
}

pub fn prompt_leave(p: &mut Prompt) {
    if p.on {
        p.member = -1;
    }
}

// ---------------------------------------------------------------------------------------------
// Stealth, the party screen and solo mode
// ---------------------------------------------------------------------------------------------

/// What reads of the player character (`this`).
pub struct StealthIn<'a> {
    pub server_creature: bool,
    /// The area's RestrictMode.
    pub restricted: bool,
    /// CSWCCreatureStats::GetCanUseSkill(2) (Stealth).
    pub can_use_stealth: bool,
    /// The base item type of the item equipped in a slot (GetEquippedItemID), None when
    /// there is none.
    pub equipped_type: &'a dyn Fn(u32) -> Option<i32>,
    /// CSWSCreatureStats::HasFeat on the server creature.
    pub has_feat: &'a dyn Fn(u16) -> bool,
    /// CSWSCreatureStats::HasSpell(0, spell, 0): the power is known.
    pub knows_power: &'a dyn Fn(u32) -> bool,
}

/// The item type of a stealth field generator (',').
pub const STEALTH_UNIT: i32 = 0x2c;

/// : whether the player may go stealth. Not without a server creature, in an area
/// with RestrictMode, or without the Stealth skill usable. Then: the belt (slot 0x400) or the
/// implant slot 0x20000 holding an item of base type 0x2c, or feat 0xc9, or one of the powers
/// 0x9c, 0x9d, 0x9e known.
pub fn can_go_stealth(s: &StealthIn) -> bool {
    if !s.server_creature || s.restricted || !s.can_use_stealth {
        return false;
    }
    let unit = [0x400, 0x20000].into_iter().any(|slot| (s.equipped_type)(slot) == Some(STEALTH_UNIT));
    unit || (s.has_feat)(0xc9) || [0x9c, 0x9d, 0x9e].into_iter().any(|p| (s.knows_power)(p))
}

pub fn stealth_button(pressed: bool, can_stealth: bool, solo: bool, party_count: usize, player: u32) -> Vec<Effect> {
    if !pressed || !can_stealth {
        return Vec::new();
    }
    if !solo && party_count != 1 {
        vec![Effect::PartyScreen(1)]
    } else {
        vec![Effect::Send(send::use_skill(2, 0, player, [0.0; 3]))]
    }
}

/// (the party button of the menu bar): the party screen in mode 0 when pressed.
pub fn party_screen_button(pressed: bool) -> Vec<Effect> {
    if pressed { vec![Effect::PartyScreen(0)] } else { Vec::new() }
}

/// CClientExoAppInternal::TogglePartyFollow (reached from CClientExoApp's
/// ): solo mode becomes `solo_now == 0` (SetSoloMode(on, 1)), then the script
/// `k_sup_solo` runs on OBJECT_INVALID with the flag 0.
pub fn toggle_party_follow(solo_now: bool) -> Vec<Effect> {
    vec![Effect::SoloMode(!solo_now), Effect::RunScript { name: "k_sup_solo", object: INVALID }]
}

// ---------------------------------------------------------------------------------------------
// The tutorial queue, SetCombatMode's HUD half, the HUD's switches
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PendingTutorial {
    pub a: u32,
    pub b: u32,
    pub c: u32,
    pub id: u8,
}

pub fn queue_tutorial(slot: &mut PendingTutorial, id: u8, a: u32, b: u32, c: u32, allowed: bool, ready: bool) -> u32 {
    if !allowed || !ready {
        return 0;
    }
    *slot = PendingTutorial { a, b, c, id };
    1
}

/// What does to the client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CombatModeEffect {
    /// CGuiInGame::RePopulateMainInterface (the action lists are rebuilt for the mode) and then
    /// the camera: RestoreCamera when the mode is now off, SetCombatCamera when on (only with a
    /// module).
    Repopulate { camera: Option<bool> },
}

/// (CClientExoApp::SetCombatMode's body): = 0 when turned off; a change
/// repopulates the main interface and swaps the camera.
pub fn set_combat_mode(mode: &mut bool, timer: &mut f32, on: bool, has_module: bool) -> Option<CombatModeEffect> {
    if !on {
        *timer = 0.0;
    }
    if *mode == on {
        return None;
    }
    *mode = on;
    Some(CombatModeEffect::Repopulate { camera: has_module.then_some(on) })
}

/// (SetLastPartyMemberTempKilled's body): `creature` is a server id
/// takes `to_client(creature)` (CClientExoAppInternal::ServerToClientObjectId) when it isn't
/// OBJECT_INVALID, exists, and is a party member.
pub fn set_last_temp_killed(slot: &mut u32, creature: u32, party_member: Option<bool>, to_client: &dyn Fn(u32) -> u32) {
    if creature != INVALID && party_member == Some(true) {
        *slot = to_client(creature);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HudBits {
    pub f6f9c: u32,
    pub f722c: u32,
    pub f70e4: u32,
    pub f732c: u32,
    pub fa904: u32,
}

impl HudBits {
    pub fn hide(&mut self) {
        self.f6f9c &= !2;
        self.f722c = self.f722c & !2 | 2;
        self.f70e4 = self.f70e4 & !2 | 2;
        self.f732c = 1;
    }

    pub fn show(&mut self) {
        self.f722c &= !2;
        if self.fa904 >> 1 & 1 != 0 {
            self.f6f9c = self.f6f9c & !2 | 2;
        }
        self.f70e4 = self.f70e4 & !2 | (self.f6f9c >> 1 & 1) << 1;
        self.f732c = 0;
    }
}

pub fn hud_switch(bits: Option<&mut HudBits>, has_gui: bool, off: bool, options_c: u32) -> Option<u32> {
    if !has_gui {
        return None;
    }
    if off {
        if let Some(b) = bits {
            b.hide();
        }
        Some(0)
    } else {
        if let Some(b) = bits {
            b.show();
        }
        Some(options_c)
    }
}

// ---------------------------------------------------------------------------------------------
// SelectIndicate
// ---------------------------------------------------------------------------------------------

/// The seconds a targeted hostile creature stays lit (0x3e800000).
pub const HILITE_HOLD: f32 = 0.25;
/// LookAt's distance for a selection.
pub const LOOK_DISTANCE: f32 = 10.0;

/// What does to the HUD side, in order (the debug dumps it
/// ends with, guarded by and, which only the game's debug options set
/// are not ported).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SelectIndicate {
    /// IndicateObject(object, 0):.
    pub indicate: u32,
    /// CSWCCreature::LookAt(object, 10.0) on party character 0; with no object LookAt(INVALID, 10.0).
    pub look_at: Option<u32>,
    /// : the combat camera's aim
    /// when the follow camera's feature 0x106a answers.
    pub camera_swing: bool,
    /// The hostile highlight: the object's Hilite and its 0.25 s entry in
    pub hilite: Option<u32>,
}

/// : `object` None for no object; `look` and `keep` its second
/// and third arguments, `combat` the client's combat mode, `camera_feature` the module
/// camera's dispatch table (0x106a), `hostile_creature` the object is a creature that IsHostile.
///
/// IndicateObject first. No object: party character 0 looks at nothing. An object: with `look`
/// party character 0 looks at it; with `look` and (`keep` or combat mode) the camera feature
/// swings the combat camera to it and, in combat mode, a hostile creature is lit for 0.25 s.
pub fn select_indicate(object: Option<u32>, look: bool, keep: bool, combat: bool, camera_feature: bool, hostile_creature: bool, has_player: bool) -> SelectIndicate {
    let mut out = SelectIndicate { indicate: object.unwrap_or(INVALID), ..Default::default() };
    match object {
        None => {
            if has_player {
                out.look_at = Some(INVALID);
            }
        }
        Some(id) => {
            if look && has_player {
                out.look_at = Some(id);
            }
            if look && (keep || combat) {
                out.camera_swing = camera_feature;
                if combat && hostile_creature {
                    out.hilite = Some(id);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn globals(e: &[Effect]) -> Vec<(&'static str, i8)> {
        e.iter().filter_map(|e| if let Effect::SetGlobal { name, value } = e { Some((*name, *value)) } else { None }).collect()
    }

    /// switch: 0x408 sets 1 and says 0xbd36, 0x409 2 / 0xbd37, 0x40a 3 / 0xbd38
    /// 0x40b 4 / 0xbd39; CANDEROUS_P_IMPLANT is written first with what the current one held
    /// even for an id that is none of them (then nothing else happens).
    #[test]
    fn the_implant_swap_in_order() {
        let e = implant_swap(0x40a, 1, 0x7a);
        assert_eq!(
            e,
            vec![
                Effect::SetGlobal { name: "CANDEROUS_P_IMPLANT", value: 1 },
                Effect::SetGlobal { name: "CANDEROUS_CUR_IMPLANT", value: 3 },
                Effect::RunScript { name: "a_swapimplant", object: 0x7a },
                Effect::Notice(0xbd38),
            ]
        );
        for (id, n, m) in [(0x408, 1, 0xbd36), (0x409, 2, 0xbd37), (0x40b, 4, 0xbd39)] {
            let e = implant_swap(id, 2, 5);
            assert_eq!(globals(&e), vec![("CANDEROUS_P_IMPLANT", 2), ("CANDEROUS_CUR_IMPLANT", n)]);
            assert_eq!(e.last(), Some(&Effect::Notice(m)));
        }
        assert_eq!(implant_swap(0x407, -3, 5), vec![Effect::SetGlobal { name: "CANDEROUS_P_IMPLANT", value: -3 }]);
        assert_eq!(implant_swap(0x40c, 0, 5).len(), 1);
    }

    #[test]
    fn the_entry_points_are_the_entries() {
        let ids: Vec<u32> = IMPLANT_ENTRY_POINTS.iter().map(|e| e.1).collect();
        assert_eq!(ids, crate::action_lists::IMPLANTS.iter().map(|e| e.0).collect::<Vec<_>>());
        assert_eq!(IMPLANT_ENTRY_POINTS.map(|e| e.0), [0x77a470, 0x77a490, 0x77a4b0, 0x77a4d0]);
    }

    /// : each behaviour's state, tutorial and message; Support depends on the class.
    #[test]
    fn the_ai_behaviours_state_and_message() {
        assert_eq!(ai_script_select(0x410, true, false), vec![Effect::SetAiState(9), Effect::Tutorial(0x3d), Effect::Notice(0x1e33c)]);
        assert_eq!(ai_script_select(0x412, true, false), vec![Effect::SetAiState(0xb), Effect::Tutorial(0x3f), Effect::Notice(0x1e33e)]);
        assert_eq!(ai_script_select(0x413, true, true), vec![Effect::SetAiState(0xc), Effect::Tutorial(0x40), Effect::Notice(0x1e33f)]);
        assert_eq!(ai_script_select(0x414, true, true), vec![Effect::SetAiState(0xd), Effect::Tutorial(0x41), Effect::Notice(0x1ec3e)]);
        assert_eq!(ai_script_select(0x414, true, false), vec![Effect::SetAiState(0xd), Effect::Tutorial(0x42), Effect::Notice(0x1ec66)]);
        // 0x411 is Defensive's id, which the list leaves out: no state, tutorial 0xff, no message.
        assert_eq!(ai_script_select(0x411, true, false), vec![Effect::Tutorial(0xff), Effect::Notice(-1)]);
        assert!(ai_script_select(0x410, false, false).is_empty());
    }

    /// CSWGuiScriptSelect's constructor: a state outside 9, 0xb, 0xc, 0xd (Defensive's 0xa
    /// included) is put to 9.
    #[test]
    fn a_stray_ai_state_goes_to_aggressive() {
        for s in [9, 0xb, 0xc, 0xd] {
            assert_eq!(ai_state_fix(s), None);
        }
        for s in [0, 8, 0xa, 0xe, 0x100] {
            assert_eq!(ai_state_fix(s), Some(9));
        }
    }

    /// : spells 0x102-0x10c say 0x1e4c2 + n; another number sets the form and says
    /// nothing; no server creature, nothing.
    #[test]
    fn a_form_says_its_name() {
        assert_eq!(form_select(0x102, true), vec![Effect::SetForm(0x102), Effect::Notice(0x1e4c2)]);
        assert_eq!(form_select(0x10c, true), vec![Effect::SetForm(0x10c), Effect::Notice(0x1e4cc)]);
        assert_eq!(form_select(0x10d, true), vec![Effect::SetForm(0x10d)]);
        assert_eq!(form_select(0x101, true), vec![Effect::SetForm(0x101)]);
        assert!(form_select(0x102, false).is_empty());
    }

    /// : 6/0x26 with the BOOL `direction == -1`, then 1000 ms of cooldown; none while
    /// the cooldown runs or in a RestrictMode area.
    #[test]
    fn swap_weapons_waits_a_second() {
        let mut cool = 0;
        let e = swap_weapons(&mut cool, false, 0x44, -1);
        assert_eq!((cool, e), (1000, vec![Effect::Send(send::input_26(0x44, 1))]));
        assert!(swap_weapons(&mut cool, false, 0x44, 0).is_empty());
        cool = 0;
        assert_eq!(swap_weapons(&mut cool, false, 0x44, 0), vec![Effect::Send(send::input_26(0x44, 0))]);
        cool = 0;
        assert!(swap_weapons(&mut cool, true, 0x44, 0).is_empty());
        assert_eq!(cool, 0);
        cool = -5;
        assert_eq!(swap_weapons(&mut cool, false, 0x44, 1).len(), 1);
    }

    /// : nothing for override 0; the right hand's item then the left's.
    #[test]
    fn the_saber_powers_both_hands() {
        assert!(saber_power(0, 1, 1, true, true).is_empty());
        assert_eq!(saber_power(1, 1, 0, true, true), vec![Effect::PowerItem { slot: 0x10, powered: 1, sound: 0 }, Effect::PowerItem { slot: 0x20, powered: 1, sound: 0 }]);
        assert_eq!(saber_power(1, 0, 1, false, true), vec![Effect::PowerItem { slot: 0x20, powered: 0, sound: 1 }]);
    }

    /// : the object's actions cleared, turned to the player (player - object), 6/8
    /// the global dialog state 1.
    #[test]
    fn the_talk_callback_turns_the_object_to_the_player() {
        let i = TalkIn { gui_ready: true, server_object: true, player: Some([5.0, 3.0, 1.0]), can_turn: true, object: 0x99, position: [2.0, 4.0, 1.0] };
        assert_eq!(talk_callback(&i), vec![Effect::ClearActions(0x99), Effect::Orient { object: 0x99, direction: [3.0, -1.0, 0.0] }, Effect::Send(send::talk(0x99, false).unwrap()), Effect::DialogState(1)]);
        assert_eq!(talk_callback(&TalkIn { can_turn: false, ..i }).len(), 3);
        assert_eq!(talk_callback(&TalkIn { player: None, ..i }).len(), 3);
        assert!(talk_callback(&TalkIn { gui_ready: false, ..i }).is_empty());
        assert!(talk_callback(&TalkIn { server_object: false, ..i }).is_empty());
    }

    struct World {
        party: Vec<(u32, [f32; 3])>,
        types: Vec<(u32, i32)>,
        usable: Vec<(Who, u32)>,
    }

    impl World {
        fn run(&self, p: &mut Prompt, gamepad: bool, item: u32, target: u32) -> Vec<Effect> {
            let base = |i: u32| self.types.iter().find(|t| t.0 == i).map(|t| t.1);
            let can = |w: Who, i: u32| self.usable.contains(&(w, i));
            let ch = |s: usize| self.party.get(s).copied();
            let w = MedicalIn { gamepad, party_count: self.party.len(), base_type: &base, can_use: &can, character: &ch, this: self.party[0] };
            medical_choice(p, &w, item, target)
        }
    }

    fn world() -> World {
        World { party: vec![(0x10, [1.0, 2.0, 3.0]), (0x11, [4.0, 5.0, 6.0]), (0x12, [7.0, 8.0, 9.0])], types: vec![(0x500, 0x19), (0x501, 0x14), (0x502, 0x2f)], usable: vec![(Who::Slot(1), 0x500), (Who::Slot(0), 0x502), (Who::Slot(2), 0x500)] }
    }

    /// : a medical item with a party of three puts the prompt up and remembers the
    /// item; the next call with a slot chosen puts it down and uses the item on that character
    /// when it may; the chosen slot goes back to -1; with no slot chosen the prompt stays.
    #[test]
    fn the_medical_prompt() {
        let w = world();
        let mut p = Prompt::default();
        assert!(w.run(&mut p, false, 0x500 | 0x4000_0000, 0).is_empty());
        assert_eq!(p, Prompt { on: true, member: -1, item: 0x500 });
        // The prompt is up and nobody is chosen yet: nothing changes.
        assert!(w.run(&mut p, false, 0x500, 0).is_empty());
        assert_eq!(p, Prompt { on: true, member: -1, item: 0x500 });
        p.member = 1;
        assert_eq!(w.run(&mut p, false, 0x500, 0), vec![Effect::UseItem { item: 0x500, target: 0x11, location: [4.0, 5.0, 6.0] }]);
        assert_eq!(p, Prompt { on: false, member: -1, item: 0x500 });
        // A character that may not use it: the prompt still goes down.
        let mut p = Prompt { on: true, member: 0, item: 0x500 };
        assert!(w.run(&mut p, false, 0x500, 0).is_empty());
        assert_eq!(p, Prompt { on: false, member: -1, item: 0x500 });
        // A slot with no character: nothing, the prompt stays.
        let mut p = Prompt { on: true, member: 5, item: 0x500 };
        assert!(w.run(&mut p, false, 0x500, 0).is_empty());
        assert!(p.on);
    }

    /// Item type 0x14 is used on `this` at once; type 0x2f skips the prompt (and leaves the prompt
    /// alone); a party of one does too, asking slot 0 (or the chosen slot).
    #[test]
    fn the_medical_shortcuts() {
        let w = world();
        // Type 0x14 is used on `this` at once; isn't asked for it.
        let mut p = Prompt::default();
        assert_eq!(w.run(&mut p, false, 0x501, 0), vec![Effect::UseItem { item: 0x501, target: 0x10, location: [1.0, 2.0, 3.0] }]);
        assert_eq!(p, Prompt::default());
        // Type 0x2f: slot 0 may use it, the prompt isn't touched.
        let mut p = Prompt { on: true, member: -1, item: 7 };
        assert_eq!(w.run(&mut p, false, 0x502, 0), vec![Effect::UseItem { item: 0x502, target: 0x10, location: [1.0, 2.0, 3.0] }]);
        assert_eq!(p, Prompt { on: true, member: -1, item: 7 });
        // A party of one.
        let solo = World { party: vec![(0x10, [0.0; 3])], types: vec![(0x500, 0x19)], usable: vec![(Who::Slot(0), 0x500)] };
        let mut p = Prompt::default();
        assert_eq!(solo.run(&mut p, false, 0x500, 0), vec![Effect::UseItem { item: 0x500, target: 0x10, location: [0.0; 3] }]);
        assert_eq!(p, Prompt::default());
    }

    /// On the gamepad the item goes straight to with the target when
    /// `this` may use it.
    #[test]
    fn the_gamepad_uses_the_item_at_once() {
        let mut w = world();
        w.usable.push((Who::This, 0x500));
        let mut p = Prompt::default();
        assert_eq!(w.run(&mut p, true, 0x500 | 0x4000_0000, 0x11), vec![Effect::UseItemEntry { item: 0x500, target: 0x11 }]);
        assert_eq!(p, Prompt::default());
        assert!(w.run(&mut p, true, 0x502, 0x11).is_empty());
        assert!(w.run(&mut p, true, 0x9999, 0x11).is_empty());
    }

    fn click(p: &mut Prompt, number: i32, count: usize, leader: Option<bool>, takes: bool) -> ButtonClick {
        let w = world();
        let base = |i: u32| w.types.iter().find(|t| t.0 == i).map(|t| t.1);
        let can = |who: Who, i: u32| w.usable.contains(&(who, i));
        let ch = |s: usize| w.party.get(s).copied();
        let m = MedicalIn { gamepad: false, party_count: count, base_type: &base, can_use: &can, character: &ch, this: w.party[0] };
        let can_take = |_s: usize| takes;
        party_button(p, &ButtonIn { pressed: true, number, party_count: count, leader, can_take: &can_take, medical: &m })
    }

    /// without the prompt: button 1 opens the level up (CanLevelUp) or the character
    /// screen; buttons 2 and 3 change character to slot 1 and 2 (slot 1 in a party of fewer than
    /// three), when that character may be taken.
    #[test]
    fn the_party_buttons() {
        let mut p = Prompt::default();
        assert_eq!(click(&mut p, 1, 3, Some(true), true), ButtonClick::LevelUp);
        assert_eq!(click(&mut p, 1, 3, Some(false), true), ButtonClick::Character);
        assert_eq!(click(&mut p, 1, 3, None, true), ButtonClick::Nothing);
        assert_eq!(click(&mut p, 2, 3, Some(false), true), ButtonClick::ChangeCharacter(1));
        assert_eq!(click(&mut p, 3, 3, Some(false), true), ButtonClick::ChangeCharacter(2));
        assert_eq!(click(&mut p, 3, 2, Some(false), true), ButtonClick::ChangeCharacter(1));
        assert_eq!(click(&mut p, 3, 3, Some(false), false), ButtonClick::Nothing);
        let b = ButtonIn { pressed: false, number: 2, party_count: 3, leader: Some(false), can_take: &|_| true, medical: &MedicalIn { gamepad: false, party_count: 3, base_type: &|_| None, can_use: &|_, _| false, character: &|_| None, this: (0, [0.0; 3]) } };
        assert_eq!(party_button(&mut p, &b), ButtonClick::Nothing);
    }

    /// With the prompt up the button picks the character: slot = button - 1 (the third button of
    /// a party that isn't three is slot 1), and the medical choice runs for the remembered item;
    /// with no party character 0 the prompt comes down.
    #[test]
    fn a_party_button_answers_the_prompt() {
        let mut p = Prompt { on: true, member: -1, item: 0x500 };
        match click(&mut p, 3, 3, Some(false), true) {
            ButtonClick::Chose(2, e) => assert_eq!(e, vec![Effect::UseItem { item: 0x500, target: 0x12, location: [7.0, 8.0, 9.0] }]),
            other => panic!("{other:?}"),
        }
        assert_eq!(p, Prompt { on: false, member: -1, item: 0x500 });
        let mut p = Prompt { on: true, member: -1, item: 0x500 };
        match click(&mut p, 3, 2, Some(false), true) {
            ButtonClick::Chose(1, e) => assert_eq!(e, vec![Effect::UseItem { item: 0x500, target: 0x11, location: [4.0, 5.0, 6.0] }]),
            other => panic!("{other:?}"),
        }
        let mut p = Prompt { on: true, member: 2, item: 0x500 };
        assert_eq!(click(&mut p, 2, 3, None, true), ButtonClick::PromptCleared);
        assert_eq!(p, Prompt { on: false, member: -1, item: 0x500 });
    }

    /// and : the hover sets the chosen slot while the prompt is up, the
    /// mouse leaving clears it; both do nothing with the prompt down.
    #[test]
    fn the_prompt_follows_the_mouse() {
        let mut p = Prompt { on: true, member: -1, item: 1 };
        prompt_hover(&mut p, Some(3));
        assert_eq!(p.member, 2);
        prompt_hover(&mut p, None);
        assert_eq!(p.member, 2);
        prompt_leave(&mut p);
        assert_eq!(p.member, -1);
        let mut q = Prompt { on: false, member: 4, item: 1 };
        prompt_hover(&mut q, Some(1));
        prompt_leave(&mut q);
        assert_eq!(q.member, 4);
    }

    fn stealth<'a>(types: &'a dyn Fn(u32) -> Option<i32>, feat: &'a dyn Fn(u16) -> bool, power: &'a dyn Fn(u32) -> bool) -> StealthIn<'a> {
        StealthIn { server_creature: true, restricted: false, can_use_stealth: true, equipped_type: types, has_feat: feat, knows_power: power }
    }

    /// : the gates (server creature, RestrictMode, the Stealth skill), then a base item
    /// type 0x2c in the belt or the implant slot 0x20000, feat 0xc9, or a power 0x9c-0x9e.
    #[test]
    fn who_may_go_stealth() {
        let none = |_: u32| None;
        let nofeat = |_: u16| false;
        let nopower = |_: u32| false;
        assert!(!can_go_stealth(&stealth(&none, &nofeat, &nopower)));
        let belt = |slot: u32| (slot == 0x400).then_some(0x2c);
        assert!(can_go_stealth(&stealth(&belt, &nofeat, &nopower)));
        let implant = |slot: u32| (slot == 0x20000).then_some(0x2c);
        assert!(can_go_stealth(&stealth(&implant, &nofeat, &nopower)));
        let other = |slot: u32| (slot == 0x400).then_some(0x2b);
        assert!(!can_go_stealth(&stealth(&other, &nofeat, &nopower)));
        let c9 = |f: u16| f == 0xc9;
        assert!(can_go_stealth(&stealth(&none, &c9, &nopower)));
        for power in [0x9c, 0x9d, 0x9e] {
            let known = move |p: u32| p == power;
            assert!(can_go_stealth(&stealth(&none, &nofeat, &known)));
        }
        let near = |p: u32| p == 0x9b || p == 0x9f;
        assert!(!can_go_stealth(&stealth(&none, &nofeat, &near)));
        assert!(!can_go_stealth(&StealthIn { server_creature: false, ..stealth(&belt, &c9, &near) }));
        assert!(!can_go_stealth(&StealthIn { restricted: true, ..stealth(&belt, &c9, &near) }));
        assert!(!can_go_stealth(&StealthIn { can_use_stealth: false, ..stealth(&belt, &c9, &near) }));
    }

    /// and : with the party table's clear and more than one
    /// character the party screen in mode 1; alone, or in solo mode, 6/7 (skill 2) for the player.
    #[test]
    fn the_stealth_button() {
        assert!(stealth_button(false, true, false, 3, 7).is_empty());
        assert!(stealth_button(true, false, false, 3, 7).is_empty());
        assert_eq!(stealth_button(true, true, false, 3, 7), vec![Effect::PartyScreen(1)]);
        assert_eq!(stealth_button(true, true, false, 1, 7), vec![Effect::Send(send::use_skill(2, 0, 7, [0.0; 3]))]);
        assert_eq!(stealth_button(true, true, true, 3, 7), vec![Effect::Send(send::use_skill(2, 0, 7, [0.0; 3]))]);
        assert_eq!(party_screen_button(true), vec![Effect::PartyScreen(0)]);
        assert!(party_screen_button(false).is_empty());
    }

    /// TogglePartyFollow: solo mode flips, then k_sup_solo runs on OBJECT_INVALID.
    #[test]
    fn solo_mode_toggles_and_runs_its_script() {
        assert_eq!(toggle_party_follow(false), vec![Effect::SoloMode(true), Effect::RunScript { name: "k_sup_solo", object: 0x7f000000 }]);
        assert_eq!(toggle_party_follow(true)[0], Effect::SoloMode(false));
    }

    /// keeps the four only when both gates hold.
    #[test]
    fn a_tutorial_waits_when_allowed() {
        let mut t = PendingTutorial::default();
        assert_eq!(queue_tutorial(&mut t, 0x15, 1, 2, 3, true, false), 0);
        assert_eq!(queue_tutorial(&mut t, 0x15, 1, 2, 3, false, true), 0);
        assert_eq!(t, PendingTutorial::default());
        assert_eq!(queue_tutorial(&mut t, 0x15, 1, 2, 3, true, true), 1);
        assert_eq!(t, PendingTutorial { a: 1, b: 2, c: 3, id: 0x15 });
    }

    /// : off clears even without a change; a change repopulates and swaps the
    /// camera (SetCombatCamera on, RestoreCamera off) when there is a module.
    #[test]
    fn combat_mode_repopulates_on_a_change() {
        let (mut mode, mut timer) = (false, 3.0);
        assert_eq!(set_combat_mode(&mut mode, &mut timer, true, true), Some(CombatModeEffect::Repopulate { camera: Some(true) }));
        assert!(mode);
        assert_eq!(set_combat_mode(&mut mode, &mut timer, true, true), None);
        assert_eq!(timer, 3.0);
        assert_eq!(set_combat_mode(&mut mode, &mut timer, false, false), Some(CombatModeEffect::Repopulate { camera: None }));
        assert_eq!((mode, timer), (false, 0.0));
        timer = 2.0;
        assert_eq!(set_combat_mode(&mut mode, &mut timer, false, true), None);
        assert_eq!(timer, 0.0);
    }

    #[test]
    fn the_last_killed_party_member() {
        let mut slot = 5;
        let to_client = |id: u32| id | 0x8000_0000;
        set_last_temp_killed(&mut slot, INVALID, Some(true), &to_client);
        set_last_temp_killed(&mut slot, 9, None, &to_client);
        set_last_temp_killed(&mut slot, 9, Some(false), &to_client);
        assert_eq!(slot, 5);
        // The slot holds the client's id for the creature (ServerToClientObjectId).
        set_last_temp_killed(&mut slot, 9, Some(true), &to_client);
        assert_eq!(slot, 0x8000_0009);
    }

    #[test]
    fn the_hud_switches() {
        let mut b = HudBits { f6f9c: 0xff, f722c: 0x1, f70e4: 0x1, f732c: 0, fa904: 0 };
        b.hide();
        assert_eq!(b, HudBits { f6f9c: 0xfd, f722c: 0x3, f70e4: 0x3, f732c: 1, fa904: 0 });
        b.show();
        assert_eq!(b, HudBits { f6f9c: 0xfd, f722c: 0x1, f70e4: 0x1, f732c: 0, fa904: 0 });
        b.fa904 = 2;
        b.show();
        assert_eq!(b.f6f9c, 0xff);
        assert_eq!(b.f70e4, 0x3);
        // : without an in-game GUI nothing; off 0 shows and takes the option's value.
        assert_eq!(hud_switch(None, false, true, 9), None);
        let mut c = HudBits::default();
        assert_eq!(hud_switch(Some(&mut c), true, true, 9), Some(0));
        assert_eq!(c.f732c, 1);
        assert_eq!(hud_switch(Some(&mut c), true, false, 9), Some(9));
        assert_eq!(c.f732c, 0);
        assert_eq!(hud_switch(None, true, false, 9), Some(9));
    }

    /// : IndicateObject always; no object: LookAt(INVALID); an object: LookAt with
    /// `look`; the camera and the hostile highlight only with `look` and (`keep` or combat), the
    /// highlight only in combat on a hostile creature.
    #[test]
    fn select_indicate_in_order() {
        let s = select_indicate(None, false, false, false, true, false, true);
        assert_eq!((s.indicate, s.look_at, s.camera_swing, s.hilite), (INVALID, Some(INVALID), false, None));
        let s = select_indicate(Some(7), true, false, false, true, true, true);
        assert_eq!(s, SelectIndicate { indicate: 7, look_at: Some(7), camera_swing: false, hilite: None });
        let s = select_indicate(Some(7), true, true, false, true, true, true);
        assert_eq!(s, SelectIndicate { indicate: 7, look_at: Some(7), camera_swing: true, hilite: None });
        let s = select_indicate(Some(7), true, false, true, false, true, true);
        assert_eq!(s, SelectIndicate { indicate: 7, look_at: Some(7), camera_swing: false, hilite: Some(7) });
        let s = select_indicate(Some(7), false, true, true, true, true, true);
        assert_eq!(s, SelectIndicate { indicate: 7, look_at: None, camera_swing: false, hilite: None });
        // No party character 0: no LookAt, the rest as before.
        let s = select_indicate(Some(7), true, true, true, true, false, false);
        assert_eq!((s.look_at, s.camera_swing), (None, true));
    }
}
