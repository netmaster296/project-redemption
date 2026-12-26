//! CSWSObject::AIActionDialogObject: the conversation-start action
//! ActionStartConversation and the client's talk request queue.
//!
//! The node: the target (object 0), the dialog's resref (string 1), private (int 2), the range
//! test (int 3: 0 a 10 m test, else GetIsInUseRange at 1.0 once), ignore the start range (int 4)
//! and the party member a cutscene conversation swaps places with (object 5).
//!
//! - a dead speaker fails (the facing hook with OBJECT_INVALID, the GUI's dialog state 0); so
//! does a client party whose characters with server creatures are all party members below 1
//! hit point
//! - with object 5 set (the second run of a cutscene conversation): while the GUI fades, the
//! action goes back to the head and fails; else a creature object 5 and the speaker swap
//! places (the speaker turned to the target), the client's character changes, and the
//! dialogue event is posted
//! - a target that isn't there, doesn't take commands or is dead fails; without a player
//! creature, or the client's view of it, the action waits (1); while the client pauses the
//! action goes back to the head (done)
//! - the GUI's dialog state 1; a creature speaker's activity reset (
//! SetActivity(4, 0, 0)) and, unless the start range is ignored, the walk: past 10 m (int 3 = 0)
//! or out of the use range at 1.0 (int 3 set, cleared for the next run) the action goes back to
//! the head behind a run to halfway between the speaker and the target's use point, range plus
//! 1 (done)
//! - a party member (not the player) starting a conversation with an object that has one starts
//! the cutscene: the party's actions cleared, members 30 m or more from the leader placed at
//! their follow points, a fade, input off, the action moved to the player with the leader as
//! object 5 (failed here); the player's own target makes the client change character
//! - a party-member target notes where it stood; the dialogue event (type 7: -1, -1
//! private, ignore range; the resref) goes from the speaker to the target, done.

use tsl_walkmesh::Vec3;

use crate::interact::{
    Call, Checked, Decline, InteractWorld, MoveToPoint, Node, Outcome, Param, ScriptEvent, dying, kind, length_squared, post_script, script_event, sub,
};

/// The client party's character in a slot, as the cutscene reads it: its server object's id
/// (CServerExoApp::ClientToServerObjectId of its +4) and its position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartyCharacter {
    pub server_id: u32,
    pub position: Vec3,
}

/// What AIActionDialogObject reads beyond `InteractWorld`, most of it the client's.
pub trait DialogWorld: InteractWorld {
    /// CClientExoApp::GetSWParty's character count (+0).
    fn party_count(&mut self) -> Checked<i32>;
    /// CSWParty::GetCharacter(i)'s CSWCCreature::GetServerCreature: its id, None when there is
    /// no character or no server creature.
    fn party_server_creature(&mut self, i: i32) -> Checked<Option<u32>>;
    /// The client party's character in `slot` (None: none).
    fn party_character(&mut self, slot: u32) -> Checked<Option<PartyCharacter>>;
    /// CGuiInGame::IsGlobalFading.
    fn global_fading(&mut self) -> Checked<bool>;
    /// The client's view of the player creature `player` (ServerToClientObjectId
    /// and its virtual at 0xc) is there.
    fn client_player_ready(&mut self, player: u32) -> Checked<bool>;
    /// CClientExoApp::GetAreaNotReadyToDisplay, GetPausedByCombat or GetAutoPaused.
    fn client_paused(&mut self) -> Checked<bool>;
    /// GetClientObjectByObjectId(GetPlayerCreatureId) : the player's creature as its
    /// client object names it (None: no client object).
    fn player_object(&mut self) -> Checked<Option<u32>>;
    /// GetClientObject(id), its virtual at 0x2c (the client creature) and that one's
    /// None without either.
    fn client_creature_3bc(&mut self, id: u32) -> Checked<Option<u32>>;
    /// CSWSCreature::GetClientCreature(id) is there.
    fn has_client_creature(&mut self, id: u32) -> Checked<bool>;
    /// The object's and whether its conversation's resref (virtual at 0x80) is valid.
    fn conversation(&mut self, id: u32) -> Checked<(u32, bool)>;
    /// A creature's byte.
    fn creature_11e8(&mut self, id: u32) -> Checked<u8>;
}

/// The node's parameters as the handler holds them.
#[derive(Clone)]
struct Args {
    target: u32,
    resref: Vec<u8>,
    private: i32,
    range_test: i32,
    ignore_range: i32,
    swap: u32,
}

impl Args {
    /// The node again (AddActionToFront(0x18, group, 3, target, 4, resref, 1, private, 1, range
    /// test, 1, ignore range, `swap_type`, swap)): object 5 goes back as an int after the 10 m
    /// walk.
    fn params(&self, swap_type_int: bool) -> Vec<Param> {
        vec![
            Param::Object(self.target),
            Param::String(self.resref.clone()),
            Param::Int(self.private),
            Param::Int(self.range_test),
            Param::Int(self.ignore_range),
            if swap_type_int { Param::Int(self.swap as i32) } else { Param::Object(self.swap) },
        ]
    }
}

/// The conversation's start fails: the facing hook with OBJECT_INVALID, the GUI's dialog
/// state 0, and if a cutscene swap had locked input (`restore_input`), unlocks input cleanly.
fn fail<W: DialogWorld + ?Sized>(world: &mut W, restore_input: bool, address: u32, test: &'static str) -> Checked<Outcome> {
    if restore_input {
        world.call(Call::InputActive(1))?;
    }
    world.call(Call::FacingHook(crate::interact::INVALID))?;
    world.call(Call::DialogState(0))?;
    crate::interact::refuse(world, address, test)
}

/// CSWSObject::AIActionDialogObject.
pub fn ai_action_dialog_object<W: DialogWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let mut a = Args {
        target: node.object(0),
        resref: node.text(1).to_vec(),
        private: node.int(2),
        range_test: node.int(3),
        ignore_range: node.int(4),
        swap: node.object(5),
    };
    let swapping = a.swap != crate::interact::INVALID;
    if world.dead(world.actor())? {
        return fail(world, swapping, 0x5d7640, "AIActionDialogObject: the speaker is dead (GetDead)");
    }
    // The client party: fail when every character with a server creature is a party member
    // below 1 hit point (with none, too).
    let count = world.party_count()?;
    if count > 0 {
        let mut all_down = true;
        for i in 0..count {
            let Some(c) = world.party_server_creature(i)? else { continue };
            if !dying(world, c)? {
                all_down = false;
                break;
            }
        }
        if all_down {
            return fail(world, swapping, 0x5d7812, "AIActionDialogObject: every character of the client's party is a party member below 1 hit point");
        }
    }
    if swapping {
        return swap(world, node, &a);
    }
    let me = world.actor();
    let Some(target) = world.object(a.target)? else { return fail(world, false, 0x5d78be, "AIActionDialogObject: the target is not a game object (GetGameObject)") };
    if !target.commandable || world.dead(a.target)? {
        return fail(world, false, 0x5d7960, "AIActionDialogObject: the target does not take commands or is dead (GetDead)");
    }
    let Some(player) = world.player_creature()? else { return Ok(Outcome::InProgress) };
    if !world.client_player_ready(player)? {
        return Ok(Outcome::InProgress);
    }
    if world.client_paused()? {
        return Ok(Outcome::InProgress);
    }
    world.call(Call::DialogState(1))?;
    let speaker = world.object(me)?.ok_or(Decline)?;
    if speaker.creature {
        world.call(Call::ResetActivity { id: me, n: 2 })?;
        world.call(Call::SetActivity { id: me, flags: 4, on: 0, extra: 0 })?;
        if a.ignore_range == 0 {
            if a.range_test == 0 {
                // Past 10 m: the walk (the squared distance stored, 10 * 10 stored, `100 < d`).
                let d = length_squared(sub(speaker.position, target.position));
                if 100.0 < d {
                    return walk(world, node, &a, speaker.position, target.area, true);
                }
            } else {
                a.range_test = 0;
                if !world.in_use_range(me, a.target, 1.0)? {
                    return walk(world, node, &a, speaker.position, target.area, false);
                }
            }
        }
    }
    // The target's virtual at 0x30 is called and its answer dropped.
    let player_object = world.player_object()?;
    if let Some(player_creature) = player_object {
        let mine = world.client_creature_3bc(me)?;
        if mine.is_some_and(|v| v != 0) && me != player_creature {
            let (field_244, valid) = world.conversation(a.target)?;
            if field_244 == 0 && valid && a.target != player_creature {
                let pc = world.object(player_creature)?.ok_or(Decline)?;
                if !pc.creature {
                    return Err(Decline);
                }
                let pcc = world.creature(player_creature)?.ok_or(Decline)?;
                if pcc.party {
                    if pcc.in_combat && world.creature_11e8(player_creature)? == 1 {
                        world.call(Call::DialogState(0))?;
                        return crate::interact::refuse(world, 0x5d83bb, "AIActionDialogObject: a party member's conversation while the player is in combat with set");
                    }
                    return cutscene(world, node, &a, player_creature);
                }
            } else if a.target == player_creature && world.client_creature_3bc(a.target)?.is_some_and(|v| v != 0) {
                world.call(Call::ChangeCharacter)?;
            }
        }
    }
    save_party_place(world, a.target)?;
    post_dialogue(world, &a)
}

/// The run to halfway between the speaker and the target's use point, range plus 1, behind the
/// action again at the head; done. The 10 m walk puts object 5 back as an int.
fn walk<W: DialogWorld + ?Sized>(world: &mut W, node: &Node, a: &Args, at: Vec3, area: u32, ten_metres: bool) -> Checked<Outcome> {
    let me = world.actor();
    let (point, range) = world.use_range(me, a.target)?;
    let range = (range as f64 + 1.0) as f32;
    let sum = [at[0] + point[0], at[1] + point[1], at[2] + point[2]];
    let mid = [0.5 * sum[0], 0.5 * sum[1], 0.5 * sum[2]];
    world.call(Call::AddActionToFront { object: me, kind: kind::DIALOG_OBJECT, group: node.group, params: a.params(ten_metres) })?;
    world.call(Call::AddMoveToFront { object: me, mv: MoveToPoint::run_to(node.group, mid, area, a.target, range) })?;
    Ok(Outcome::Complete)
}

/// A party-member target notes where it stood when the conversation began ( = 1, its
/// position and facing).
fn save_party_place<W: DialogWorld + ?Sized>(world: &mut W, id: u32) -> Checked<()> {
    let Some(o) = world.object(id)? else { return Ok(()) };
    if !o.creature {
        return Ok(());
    }
    if world.creature(id)?.is_some_and(|c| c.party) {
        world.call(Call::SavePartyPlace { id, position: o.position, facing: o.facing })?;
    }
    Ok(())
}

/// The dialogue event (type 7: integers -1, -1, private, ignore the range; string 0 the
/// resref) from the speaker to the target, now; done.
fn post_dialogue<W: DialogWorld + ?Sized>(world: &mut W, a: &Args) -> Checked<Outcome> {
    let me = world.actor();
    let event = ScriptEvent { kind: script_event::DIALOGUE, integers: vec![-1, -1, a.private, a.ignore_range], strings: vec![a.resref.clone()], objects: Vec::new() };
    post_script(world, me, a.target, event)?;
    Ok(Outcome::Complete)
}

/// The second run of a cutscene conversation (object 5 set): yield cleanly while the fade runs,
/// then swap places with object 5 (if still a valid creature), ALWAYS restoring `InputActive(1)`
/// on every non-fading exit so the player is never permanently locked out of controls.
fn swap<W: DialogWorld + ?Sized>(world: &mut W, _node: &Node, a: &Args) -> Checked<Outcome> {
    let me = world.actor();
    if world.global_fading()? {
        return Ok(Outcome::InProgress);
    }
    let other = world.object(a.swap)?;
    if let Some(o) = other.filter(|o| o.creature) {
        let Some(speaker) = world.object(me)? else {
            let _ = world.call(Call::InputActive(1));
            return Err(Decline);
        };
        let saved = speaker.position;
        let position = o.position;
        let mut facing = o.facing;
        if world.creature(a.swap)?.is_some_and(|c| c.party) {
            world.call(Call::SavePartyPlace { id: a.swap, position, facing: o.facing })?;
        }
        if let Some(t) = world.object(a.target)? {
            facing = sub(t.position, position);
        }
        world.call(Call::SetPosition { id: me, position })?;
        world.call(Call::SetOrientation { id: me, facing })?;
        world.call(Call::SetPosition { id: a.swap, position: saved })?;
        if world.client_creature_3bc(me)?.is_some() {
            world.call(Call::ClientSetPosition { id: me, position })?;
            world.call(Call::ClientSetOrientation { id: me, facing })?;
        }
        if world.has_client_creature(a.swap)? {
            world.call(Call::ClientCreatureSetPosition { id: a.swap, position: saved })?;
        }
        world.call(Call::ChangeCharacter)?;
        world.call(Call::GuiDialogMember(a.swap))?;
    }
    world.call(Call::InputActive(1))?;
    if world.object(a.target)?.is_none() || world.dead(a.target)? {
        return fail(world, false, 0x5d9499, "AIActionDialogObject: cutscene target became invalid or dead during fade");
    }
    post_dialogue(world, a)
}

/// A party member that isn't the player starts a conversation: the leader's and the members'
/// actions cleared, members 30 m or more from the leader placed at their follow points, the
/// fade, input off, a dying player revived, and the action moved to the player with the leader as
/// object 5; failed here.
fn cutscene<W: DialogWorld + ?Sized>(world: &mut W, node: &Node, a: &Args, player: u32) -> Checked<Outcome> {
    let leader_character = world.party_character(0)?.ok_or(Decline)?;
    let leader = world.object(leader_character.server_id)?.ok_or(Decline)?;
    if !leader.creature {
        return Err(Decline);
    }
    let leader_at = leader.position;
    world.call(Call::ClientClearAllActions { slot: 0 })?;
    world.call(Call::ClearAllActions { id: leader.id, flag: 1 })?;
    for slot in 1..3 {
        let Some(c) = world.party_character(slot)? else { continue };
        if world.object(c.server_id)?.is_some_and(|o| o.creature) {
            world.call(Call::ClearAllActions { id: c.server_id, flag: 1 })?;
            world.call(Call::ClientClearAllActions { slot })?;
        }
        // `fcomp 900.0; test ah, 1; jne`: placed unless nearer (or unordered).
        let d = length_squared(sub(leader_at, c.position));
        if d as f64 >= 900.0 {
            world.call(Call::PlaceFollower { slot })?;
        }
    }
    let needs_revive = dying(world, player)?;
    let again = Args { swap: leader.id, ..a.clone() };
    world.call(Call::StartGlobalFade)?;
    world.call(Call::InputActive(0))?;
    world.call(Call::GuiF78(1))?;
    if needs_revive {
        world.call(Call::Revive { id: player })?;
    }
    if let Err(e) = world.call(Call::AddActionToFront { object: player, kind: kind::DIALOG_OBJECT, group: node.group, params: again.params(false) }) {
        let _ = world.call(Call::InputActive(1));
        return Err(e);
    }
    crate::interact::refuse(world, 0x5d8cb4, "AIActionDialogObject: a party member that is not the player starts a conversation: the action moves to the player (not an error)")
}
