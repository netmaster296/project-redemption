//! tsl-party's World over the simulation (sim/src/party_world.rs, "tsl-sim: the
//! party's World"): the party's experience, the available NPCs and puppets, solo mode and
//! influence as scripts call them, on the 201TEL test save (needs the install and the save
//! skipped without them).

use std::path::PathBuf;

use tsl_nwscript::commands::INVALID;
use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::party_world::Call;
use tsl_sim::script::{ENGINE_LOCATION, Engine, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

/// The install and a test save; None (skipped) without them.
fn places(save: &str) -> Option<(PathBuf, PathBuf)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join(save);
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or {save:?}; skipped");
        return None;
    }
    Some((game, save))
}

/// The save loaded and run to the end of its load events.
fn loaded(save: &str) -> Option<(Runner, PathBuf, PathBuf)> {
    let (game, dir) = places(save)?;
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &dir).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some((r, game, dir))
}

fn call(r: &mut Runner, name: &str, args: &[Value]) -> Vec<Value> {
    match r.engine_call(name, args, INVALID) {
        tsl_sim::script::Answer::Push(values) => values,
        other => panic!("{name}: {other:?}"),
    }
}

fn int(r: &mut Runner, name: &str, args: &[Value]) -> i32 {
    match call(r, name, args).as_slice() {
        [Value::Int(i)] => *i,
        other => panic!("{name}: {other:?}"),
    }
}

fn object(r: &mut Runner, name: &str, args: &[Value]) -> u32 {
    match call(r, name, args).as_slice() {
        [Value::Object(o)] => *o,
        other => panic!("{name}: {other:?}"),
    }
}

fn s(t: &str) -> Value {
    Value::String(t.into())
}

fn xp(r: &Runner, id: u32) -> u32 {
    match r.server.area.as_ref().unwrap().get(ObjectId(id)) {
        Some(Thing::Creature(c)) => c.data.stats.experience,
        _ => panic!("no creature {id:x}"),
    }
}

fn level(r: &Runner, id: u32) -> u8 {
    tsl_sim::levelup::creature_level(r, id).unwrap()
}

fn global(r: &mut Runner, name: &str) -> i32 {
    int(r, "GetGlobalNumber", &[s(name)])
}

fn pool(r: &Runner) -> i64 {
    r.server.party.table.as_ref().unwrap().xp_pool
}

/// The calls the party made of the client since `from`.
fn calls(r: &Runner, from: usize) -> Vec<Call> {
    r.server.party.calls[from..].to_vec()
}

/// The player, Atton and Mira of the 201TEL save.
fn trio(r: &Runner) -> (u32, u32, u32) {
    let p = &r.server.party;
    assert_eq!(p.npcs, [-1, 0, 7], "the player, Atton and Mira");
    (p.creatures[0], p.creatures[1], p.creatures[2])
}

fn location(r: &mut Runner, position: [f32; 3]) -> Value {
    let h = r.new_engine(Engine::Location { position, orientation: [1.0, 0.0, 0.0] });
    Value::Engine(ENGINE_LOCATION, h)
}

#[test]
fn plot_experience_goes_to_the_pool_the_members_and_the_player() {
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    let (player, atton, mira) = trio(&r);
    assert_eq!((xp(&r, player), xp(&r, atton), xp(&r, mira), pool(&r)), (414_617, 380_950, 378_852, 473_564));
    let log = r.server.party.calls.len();
    // GivePlotXP("Telos_Plot_Base_XP", 100): plot.2da's row of that label gives 1000.
    call(&mut r, "GivePlotXP", &[s("Telos_Plot_Base_XP"), Value::Int(100)]);
    assert_eq!((xp(&r, player), xp(&r, atton), xp(&r, mira), pool(&r)), (415_617, 381_750, 379_652, 474_564));
    // The player's message (0x8f, the amount) and then the GUI's notice 2: order.
    assert_eq!(calls(&r, log), [Call::Feedback { creature: player, message: 0x8f, integer: Some(1000) }, Call::Notice { kind: 2, value: 1000 }]);
    // A percentage of the row (50%: 500, 400 for a member) and a label plot.2da lacks (nothing).
    call(&mut r, "GivePlotXP", &[s("telos_plot_base_xp"), Value::Int(50)]);
    assert_eq!((xp(&r, player), xp(&r, atton), pool(&r)), (416_117, 382_150, 475_064), "labels ignore case");
    let before = r.server.party.calls.len();
    call(&mut r, "GivePlotXP", &[s("no_such_plot_label"), Value::Int(100)]);
    assert_eq!((xp(&r, player), pool(&r), r.server.party.calls.len()), (416_117, 475_064, before), "no row: the table's default is 0");
}

#[test]
fn give_xp_to_creature_gives_the_party_the_experience() {
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    let (player, atton, mira) = trio(&r);
    let log = r.server.party.calls.len();
    // : whoever the creature is, the party gets the experience, and a party member's
    // creature also puts the GUI's notice 2 up first.
    call(&mut r, "GiveXPToCreature", &[Value::Object(mira), Value::Int(1000)]);
    assert_eq!((xp(&r, player), xp(&r, atton), xp(&r, mira), pool(&r)), (415_617, 381_750, 379_652, 474_564));
    assert_eq!(calls(&r, log), [Call::Notice { kind: 2, value: 1000 }, Call::Feedback { creature: player, message: 0x8f, integer: Some(1000) }]);
    // A creature that isn't in the party (a creature of the module): no notice, the same share.
    let other = r.server.area.as_ref().unwrap().objects.values().find_map(|t| match t {
        Thing::Creature(c) if c.data.object.id.0 != player && !r.server.party.creatures.contains(&c.data.object.id.0) => Some(c.data.object.id.0),
        _ => None,
    });
    let other = other.expect("a creature of 201TEL that isn't the party's");
    let log = r.server.party.calls.len();
    call(&mut r, "GiveXPToCreature", &[Value::Object(other), Value::Int(200)]);
    assert_eq!((xp(&r, player), xp(&r, atton), pool(&r)), (415_817, 381_910, 474_764));
    assert_eq!(calls(&r, log), [Call::Feedback { creature: player, message: 0x8f, integer: Some(200) }], "no notice for a creature outside the party");
    // 0 or less, and an object that isn't a creature: nothing.
    let log = r.server.party.calls.len();
    for (target, amount) in [(mira, 0), (mira, -50), (INVALID, 100), (0x1234_5678, 100)] {
        call(&mut r, "GiveXPToCreature", &[Value::Object(target), Value::Int(amount)]);
    }
    assert_eq!((xp(&r, player), pool(&r), r.server.party.calls.len()), (415_817, 474_764, log));
}

#[test]
fn set_xp_sets_the_experience_and_never_lowers_it() {
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    let (player, atton, _) = trio(&r);
    // : SetExperience(xp, 1) on the creature: a member's field, no pool, no message.
    let log = r.server.party.calls.len();
    call(&mut r, "SetXP", &[Value::Object(atton), Value::Int(390_000)]);
    assert_eq!((xp(&r, atton), pool(&r), level(&r, atton)), (390_000, 473_564, 28));
    assert!(calls(&r, log).is_empty());
    // Lower than the creature has: refused (the game logs it); negative: the handler returns first.
    call(&mut r, "SetXP", &[Value::Object(atton), Value::Int(100)]);
    call(&mut r, "SetXP", &[Value::Object(atton), Value::Int(-1)]);
    assert_eq!(xp(&r, atton), 390_000);
    // The player crossing 435,000 (level 30's): "you can level up" (0xb) once, the level-up dialog's
    // script k_level_dlg with its global set, G_PC_LEVEL the level the experience reaches.
    r.server.globals.set(b"000_Level_Dlg_Fired", tsl_nwscript::commands::globals::Kind::Number, 0);
    call(&mut r, "SetXP", &[Value::Object(player), Value::Int(434_900)]);
    assert_eq!((global(&mut r, "G_PC_LEVEL"), global(&mut r, "000_Level_Dlg_Fired")), (29, 0), "not yet");
    let log = r.server.party.calls.len();
    call(&mut r, "SetXP", &[Value::Object(player), Value::Int(435_000)]);
    assert_eq!(xp(&r, player), 435_000);
    assert_eq!((global(&mut r, "G_PC_LEVEL"), global(&mut r, "000_Level_Dlg_Fired")), (29, 1), "SetXP doesn't touch G_PC_LEVEL; the dialog fired");
    assert_eq!(calls(&r, log), [Call::Feedback { creature: player, message: 0xb, integer: None }, Call::Script("k_level_dlg".into())]);
    // The party's experience then does: AddExperience writes G_PC_LEVEL for a player-made character.
    call(&mut r, "GiveXPToCreature", &[Value::Object(player), Value::Int(10)]);
    assert_eq!(global(&mut r, "G_PC_LEVEL"), 30);
}

#[test]
fn a_member_who_can_level_up_does_when_the_option_is_on() {
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    let (_, atton, mira) = trio(&r);
    call(&mut r, "SetXP", &[Value::Object(atton), Value::Int(405_900)]);
    // 200 gives Atton 160: 406,060 reaches level 29's 406,000. Without the option nothing happens
    // to the level (the member can level up from the sheet's button).
    call(&mut r, "GiveXPToCreature", &[Value::Object(atton), Value::Int(200)]);
    assert_eq!((xp(&r, atton), level(&r, atton)), (406_060, 28));
    assert_eq!(tsl_sim::levelup::can_level_up(&r, atton), Some(true));
    assert_eq!((xp(&r, mira), level(&r, mira)), (378_852 + 160, 28));
    // With it, takes the level in the same call.
    r.server.party.auto_level_up = true;
    call(&mut r, "GiveXPToCreature", &[Value::Object(atton), Value::Int(1)]);
    assert_eq!((xp(&r, atton), level(&r, atton)), (406_061, 29), "xp 1 gives ceil(0.8) = 1");
    assert_eq!(tsl_sim::levelup::can_level_up(&r, atton), Some(false));
    assert_eq!(level(&r, mira), 28, "Mira's experience didn't reach it");
}

#[test]
fn an_npc_made_available_from_a_template_catches_up_with_the_pool() {
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    let table = |r: &Runner| r.server.party.table.clone().unwrap();
    assert!(!table(&r).npcs[4].available && !table(&r).npcs[10].available, "Handmaiden and Hanharr haven't joined");
    assert_eq!(int(&mut r, "IsAvailableCreature", &[Value::Int(4)]), 0);
    let player = r.server.party.creatures[0];
    if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(player)) {
        c.data.stats.faction = 7;
    }
    let ids = r.server.ids;
    let log = r.server.party.calls.len();
    // / : the template's creature loaded (an id, then its items')
    // the NPC available, its experience the pool's share: 473,564 x 0.8f = 378,851 (truncated
    // the template's levels are worth less), none of it scaled again (the creature isn't an NPC
    // of the table yet: only row 13's 100 applies); the creature written as availnpc4 and deleted.
    assert_eq!(int(&mut r, "AddAvailableNPCByTemplate", &[Value::Int(4), s("p_handmaiden")]), 1);
    assert_ne!(r.server.ids, ids, "the template's creature took ids");
    assert_eq!(int(&mut r, "IsAvailableCreature", &[Value::Int(4)]), 1);
    assert!(table(&r).npcs[4].selectable);
    let (written, _) = r.server.party.npc_saved.get(&4).expect("availnpc4 written").clone();
    assert_eq!(written.stats.experience, written.joining_xp + 378_851, "JoiningXP 0 and the pool's share on the template's own");
    assert_eq!(written.joining_xp, 0);
    assert_eq!(written.stats.faction, 7, "the player's faction");
    assert_eq!(written.stats.movement_rate, 0, "SetMovementRate(0)");
    assert!(r.server.area.as_ref().unwrap().objects.values().all(|t| !matches!(t, Thing::Creature(c) if c.data.object.id == written.object.id)), "the template's creature never joined the area");
    assert!(calls(&r, log).contains(&Call::NotModelled("(alignment from influence)")));
    // Already available, out of range, a template that isn't there: 0 and nothing changes.
    let ids = r.server.ids;
    assert_eq!(int(&mut r, "AddAvailableNPCByTemplate", &[Value::Int(4), s("p_handmaiden")]), 0);
    assert_eq!(int(&mut r, "AddAvailableNPCByTemplate", &[Value::Int(12), s("p_hanharr")]), 0);
    assert_eq!(int(&mut r, "AddAvailableNPCByTemplate", &[Value::Int(10), s("no_such_template")]), 0);
    assert!(!table(&r).npcs[10].available);
    assert_ne!(r.server.ids, ids, "the template that isn't there still used an id (the constructor's)");
    // The file the game wrote is the creature SpawnAvailableNPC makes: with her experience.
    let at = r.creature_of(r.server.party.creatures[0]).unwrap().data.object.position();
    let spot = location(&mut r, at);
    let hm = object(&mut r, "SpawnAvailableNPC", &[Value::Int(4), spot]);
    assert_ne!(hm, INVALID);
    assert_eq!(xp(&r, hm), written.stats.experience, "nothing to catch up: her experience is the pool's share or more");
    assert_eq!((r.server.ai.levels.get(&hm), r.creature_of(hm).unwrap().data.stats.faction), (Some(&3), 7), "AI level 3, the player's faction");
    assert_eq!(r.creature_of(hm).unwrap().data.object.orientation(), [1.0, 0.0, 0.0], "facing the location's way");
    // RemoveAvailableNPC: 1 for an available NPC, then 0.
    assert_eq!(int(&mut r, "RemoveAvailableNPC", &[Value::Int(4)]), 1);
    assert_eq!((int(&mut r, "IsAvailableCreature", &[Value::Int(4)]), int(&mut r, "RemoveAvailableNPC", &[Value::Int(4)])), (0, 0));
    assert_eq!(int(&mut r, "RemoveAvailableNPC", &[Value::Int(11)]), 1);
    assert_eq!(int(&mut r, "RemoveAvailableNPC", &[Value::Int(-1)]), 0);
}

#[test]
fn an_npc_made_available_from_a_creature_takes_its_levels_or_the_pools_share() {
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    let (_, atton, _) = trio(&r);
    // A creature of the module takes Hanharr's number (10): a creature of level L is worth
    // 1000 x L x (L - 1) / 2; the pool's share is 378,851, so a creature worth less gets that
    // (as AddExperience(target) on its own experience), one worth more gets the difference.
    let other = r.server.area.as_ref().unwrap().objects.values().find_map(|t| match t {
        Thing::Creature(c) if !r.server.party.creatures.contains(&c.data.object.id.0) => Some((c.data.object.id.0, c.data.stats.experience)),
        _ => None,
    });
    let (other, own) = other.unwrap();
    assert_eq!(int(&mut r, "AddAvailableNPCByObject", &[Value::Int(10), Value::Object(other)]), 1);
    assert_eq!(xp(&r, other), own + 378_851);
    assert!(r.server.party.table.as_ref().unwrap().npcs[10].available);
    // An NPC already available, an object that isn't a creature, a number out of range: 0.
    assert_eq!(int(&mut r, "AddAvailableNPCByObject", &[Value::Int(10), Value::Object(other)]), 0);
    assert_eq!(int(&mut r, "AddAvailableNPCByObject", &[Value::Int(4), Value::Object(INVALID)]), 0);
    assert_eq!(int(&mut r, "AddAvailableNPCByObject", &[Value::Int(13), Value::Object(atton)]), 0);
    assert!(!r.server.party.table.as_ref().unwrap().npcs[4].available);
}

#[test]
fn the_puppets_spawn_join_and_know_their_owners() {
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    let (player, atton, _) = trio(&r);
    let table = |r: &Runner| r.server.party.table.clone().unwrap();
    assert!(table(&r).puppets_available[0].available, "the remote is available in the save");
    assert!(table(&r).puppets.is_empty());
    let at = r.creature_of(player).unwrap().data.object.position();
    let spot = location(&mut r, [at[0] + 3.0, at[1], at[2]]);
    // SpawnAvailablePUP: the remote's creature loaded from availpup0 (new ids), cleared of
    // actions, put into the area at the location's safe place, facing the location's way.
    let ids = r.server.ids;
    let remote = object(&mut r, "SpawnAvailablePUP", &[Value::Int(0), spot.clone()]);
    assert_ne!(remote, INVALID);
    assert_ne!(r.server.ids, ids);
    let c = r.creature_of(remote).expect("in the area");
    assert_eq!(c.data.object.orientation(), [1.0, 0.0, 0.0]);
    assert!(((c.data.object.position()[0] - (at[0] + 3.0)).powi(2) + (c.data.object.position()[1] - at[1]).powi(2)).sqrt() < 20.0);
    assert!(r.server.area.as_ref().unwrap().list.contains(&ObjectId(remote)), "in the area's list");
    // Spawning it again finds the creature already made (GetNPCObject's twin) and moves it.
    assert_eq!(object(&mut r, "SpawnAvailablePUP", &[Value::Int(0), spot]), remote);
    // Not available or out of range: OBJECT_INVALID.
    let spot = location(&mut r, at);
    assert_eq!(object(&mut r, "SpawnAvailablePUP", &[Value::Int(1), spot.clone()]), INVALID);
    assert_eq!(object(&mut r, "SpawnAvailablePUP", &[Value::Int(5), spot]), INVALID);
    assert_eq!(int(&mut r, "GetIsPuppet", &[Value::Object(remote)]), 0);
    assert_eq!(object(&mut r, "GetPUPOwner", &[Value::Object(remote)]), INVALID, "nobody owns it yet");
    assert_eq!(int(&mut r, "AddPartyPuppet", &[Value::Int(0), Value::Object(remote)]), 1);
    assert_eq!((int(&mut r, "GetIsPuppet", &[Value::Object(remote)]), table(&r).puppets), (1, vec![0]));
    assert_eq!(r.server.ai.levels.get(&remote), Some(&4), "takes the AI level to 4");
    assert_eq!(int(&mut r, "AddPartyPuppet", &[Value::Int(0), Value::Object(remote)]), 0, "a member already");
    assert_eq!(int(&mut r, "AddPartyPuppet", &[Value::Int(1), Value::Object(remote)]), 0, "the creature is another puppet's, and puppet 1 isn't available");
    assert_eq!(int(&mut r, "AddPartyPuppet", &[Value::Int(0), Value::Object(INVALID)]), 0);
    assert_eq!(int(&mut r, "GetIsPuppet", &[Value::Object(atton)]), 0);
    assert_eq!(int(&mut r, "GetIsPuppet", &[Value::Object(INVALID)]), 0);
    // AssignPUP(0, 0): Atton's creature takes puppet 0 (both must be available); he is its owner.
    assert_eq!(int(&mut r, "AssignPUP", &[Value::Int(0), Value::Int(0)]), 1);
    assert_eq!(r.creature_of(atton).unwrap().data.assigned_pup, 0);
    assert_eq!(object(&mut r, "GetPUPOwner", &[Value::Object(remote)]), atton);
    assert_eq!(object(&mut r, "GetPUPOwner", &[Value::Object(atton)]), INVALID, "Atton isn't a puppet");
    assert_eq!(int(&mut r, "AssignPUP", &[Value::Int(1), Value::Int(0)]), 0, "puppet 1 isn't available");
    assert_eq!(int(&mut r, "AssignPUP", &[Value::Int(0), Value::Int(4)]), 0, "Handmaiden isn't");
}

#[test]
fn a_puppet_made_available_from_a_template() {
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    // AddAvailablePUPByTemplate(1, "p_remote"): puppet 1 available, in faction 0x17, movement rate 6
    // the creature written as availpup1.
    assert_eq!(int(&mut r, "AddAvailablePUPByTemplate", &[Value::Int(1), s("p_remote")]), 1);
    assert!(r.server.party.table.as_ref().unwrap().puppets_available[1].available);
    let (written, _) = r.server.party.puppet_saved.get(&1).expect("availpup1 written").clone();
    assert_eq!((written.stats.faction, written.stats.movement_rate), (0x17, 6));
    assert_eq!(int(&mut r, "AddAvailablePUPByTemplate", &[Value::Int(1), s("p_remote")]), 0, "available already");
    let at = r.creature_of(r.server.party.creatures[0]).unwrap().data.object.position();
    let spot = location(&mut r, at);
    let pup = object(&mut r, "SpawnAvailablePUP", &[Value::Int(1), spot]);
    assert_ne!(pup, INVALID, "the file the game wrote makes the creature");
    // By object: the remote just spawned becomes puppet 2.
    assert_eq!(int(&mut r, "AddAvailablePUPByObject", &[Value::Int(2), Value::Object(pup)]), 1);
    assert!(r.server.party.table.as_ref().unwrap().puppets_available[2].available);
}

#[test]
fn solo_mode_follows_the_script() {
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    assert_eq!(int(&mut r, "GetSoloMode", &[]), 0);
    call(&mut r, "SetSoloMode", &[Value::Int(1)]);
    assert_eq!(int(&mut r, "GetSoloMode", &[]), 1);
    assert!(r.server.party.table.as_ref().unwrap().solo_mode);
    call(&mut r, "SetSoloMode", &[Value::Int(0)]);
    assert_eq!(int(&mut r, "GetSoloMode", &[]), 0);
}

#[test]
fn influence_is_clamped_and_announced() {
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    let influence = |r: &Runner, npc: usize| r.server.party.table.as_ref().unwrap().influence[npc];
    assert_eq!((influence(&r, 0), influence(&r, 4)), (98, -1));
    let log = r.server.party.calls.len();
    // : SetInfluence clamps to 0-100; a rise is the GUI's notice 9 (with the NPC's number) and
    // on the NPC's creature (Atton has one).
    call(&mut r, "SetInfluence", &[Value::Int(0), Value::Int(150)]);
    assert_eq!((influence(&r, 0), int(&mut r, "GetInfluence", &[Value::Int(0)])), (100, 100));
    assert_eq!(calls(&r, log), [Call::Notice { kind: 9, value: 0 }, Call::NotModelled("(alignment from influence)")]);
    // The same value again: nothing is announced.
    let log = r.server.party.calls.len();
    call(&mut r, "SetInfluence", &[Value::Int(0), Value::Int(100)]);
    assert_eq!(calls(&r, log), []);
    // A fall: notice 10. ModifyInfluence adds to it, clamped.
    call(&mut r, "ModifyInfluence", &[Value::Int(0), Value::Int(-30)]);
    assert_eq!(influence(&r, 0), 70);
    assert_eq!(calls(&r, log)[0], Call::Notice { kind: 10, value: 0 });
    call(&mut r, "ModifyInfluence", &[Value::Int(0), Value::Int(i32::MAX)]);
    assert_eq!(influence(&r, 0), 0, "the sum wraps negative: the game's `jns` clamps it to 0");
    call(&mut r, "ModifyInfluence", &[Value::Int(0), Value::Int(1000)]);
    assert_eq!(influence(&r, 0), 100);
    // An influence not read yet (-1) starts from 50; Handmaiden has no creature to update.
    let log = r.server.party.calls.len();
    call(&mut r, "ModifyInfluence", &[Value::Int(4), Value::Int(10)]);
    assert_eq!(influence(&r, 4), 60);
    assert_eq!(calls(&r, log), [Call::Notice { kind: 9, value: 4 }]);
    call(&mut r, "SetInfluence", &[Value::Int(4), Value::Int(-5)]);
    assert_eq!(influence(&r, 4), 0);
    // A value of 0 unlocks achievement 37 (0x25) in the table's setter.
    assert!(r.server.party.calls.contains(&Call::Achievement(0x25)));
    // A number past the NPCs: the table isn't written, the notice still follows the comparison of
    // the old value read as 0 with the new.
    let log = r.server.party.calls.len();
    call(&mut r, "SetInfluence", &[Value::Int(12), Value::Int(50)]);
    assert_eq!(calls(&r, log), [Call::Notice { kind: 9, value: 12 }]);
    assert_eq!(r.server.party.table.as_ref().unwrap().influence.len(), 12);
}

#[test]
fn a_quest_step_gives_the_party_its_experience_and_the_notice() {
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    let (player, atton, mira) = trio(&r);
    let me = player;
    let call_as = |r: &mut Runner, name: &str, args: &[Value]| match r.engine_call(name, args, me) {
        tsl_sim::script::Answer::Push(v) => v,
        other => panic!("{name}: {other:?}"),
    };
    // Tutorial_Garage's step 20 is worth 5% of plot.2da's row 3 (1000): 50, a member's share 40.
    call_as(&mut r, "RemoveJournalQuestEntry", &[s("tutorial_garage")]);
    let log = r.server.party.calls.len();
    call_as(&mut r, "AddJournalQuestEntry", &[s("Tutorial_Garage"), Value::Int(20)]);
    assert_eq!(r.server.party.journal_xp, [50]);
    assert_eq!((xp(&r, player), xp(&r, atton), xp(&r, mira), pool(&r)), (414_667, 380_990, 378_892, 473_614));
    assert_eq!(calls(&r, log), [Call::Feedback { creature: player, message: 0x8f, integer: Some(50) }, Call::Notice { kind: 2, value: 50 }]);
    // Given once: the step again, and a lower one, give nothing more.
    call_as(&mut r, "AddJournalQuestEntry", &[s("Tutorial_Garage"), Value::Int(20)]);
    assert_eq!(xp(&r, player), 414_667);
}

/// The sim's own AddPartyMember / RemovePartyMember and tsl-party's lifts of the same functions
/// leave the party the same.
#[test]
fn the_lifted_party_functions_and_the_sims_own_leave_the_same_party() {
    let Some((mut a, _, _)) = loaded("201TEL") else { return };
    let Some((mut b, _, _)) = loaded("201TEL") else { return };
    let mira = a.server.party.creatures[2];
    assert_eq!(int(&mut a, "RemovePartyMember", &[Value::Int(7)]), 1);
    assert_eq!(int(&mut a, "AddPartyMember", &[Value::Int(7), Value::Object(mira)]), 1);
    let r = tsl_sim::party_world::run(&mut b, |w| tsl_party::members::remove_npc_from_party(w, 7).and_then(|gone| tsl_party::members::add_npc_to_party(w, 7, mira).map(|added| (gone, added))));
    assert_eq!(r, Ok((1, 1)));
    let (pa, pb) = (&a.server.party, &b.server.party);
    assert_eq!((&pa.creatures, &pa.npcs, &pa.client_slots), (&pb.creatures, &pb.npcs, &pb.client_slots));
    let members = |p: &tsl_sim::server::Party| p.table.as_ref().unwrap().members.clone();
    assert_eq!(members(pa), members(pb));
    let flags = |r: &Runner| (r.creature_of(mira).unwrap().data.party_member, r.server.ai.levels.get(&mira).copied());
    assert_eq!(flags(&a), flags(&b));
}

/// UpdateMembers writes each member's creature as availnpcN when the party leaves, and the next
/// module's members are made from those files: the experience a member was given comes along,
/// and so does an NPC a script made available that the save never held.
#[test]
fn the_members_experience_and_a_new_member_come_to_the_next_module() {
    let Some((mut r, _, save)) = loaded("201TEL") else { return };
    let (_, atton, mira) = trio(&r);
    call(&mut r, "GiveXPToCreature", &[Value::Object(atton), Value::Int(1000)]);
    assert_eq!((xp(&r, atton), xp(&r, mira)), (381_750, 379_652));
    // Mira leaves; Handmaiden (not in the save) is made available from her template, spawned and joins.
    assert_eq!(int(&mut r, "RemoveNPCFromPartyToBase", &[Value::Int(7)]), 1);
    assert_eq!(int(&mut r, "AddAvailableNPCByTemplate", &[Value::Int(4), s("p_handmaiden")]), 1);
    let at = r.creature_of(r.server.party.creatures[0]).unwrap().data.object.position();
    let spot = location(&mut r, at);
    let hm = object(&mut r, "SpawnAvailableNPC", &[Value::Int(4), spot]);
    assert_eq!(int(&mut r, "AddPartyMember", &[Value::Int(4), Value::Object(hm)]), 1);
    let hm_xp = xp(&r, hm);
    assert!(hm_xp >= 378_851);
    assert_eq!(r.server.party.npcs, [-1, 0, 4]);

    r.server.enter_module_at(&save, "202TEL", Some(b"from_201tel")).unwrap();
    assert_eq!(r.server.party.npcs, [-1, 0, 4], "the table's members, Handmaiden made from the file the script wrote");
    let (atton, hm) = (r.server.party.creatures[1], r.server.party.creatures[2]);
    assert_eq!((xp(&r, atton), xp(&r, hm)), (381_750, hm_xp), "the experience came along");
    assert_eq!(level(&r, atton), 28);
}

/// catch-up: a member whose experience (less JoiningXP) is below the pool times
/// PercentXP gets the pool less its experience's share back, scaled by PercentXP again.
#[test]
fn a_spawned_member_below_the_pool_catches_up() {
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    assert_eq!(int(&mut r, "AddAvailableNPCByTemplate", &[Value::Int(4), s("p_handmaiden")]), 1);
    // The file the game wrote for her says 1000 (and JoiningXP 0).
    {
        let (c, _) = r.server.party.npc_saved.get_mut(&4).unwrap();
        c.stats.experience = 1000;
        c.joining_xp = 0;
    }
    let at = r.creature_of(r.server.party.creatures[0]).unwrap().data.object.position();
    let spot = location(&mut r, at);
    let hm = object(&mut r, "SpawnAvailableNPC", &[Value::Int(4), spot]);
    // 1000 is below 473,564 x 0.8f = 378,851: her share of 1000 is 1000 / 80 x 100 = 1250, the
    // pool less it 472,314 x 0.8f = 377,851.2, rounded up 377,852: 378,852 in all, the experience
    // every other NPC of the save has (the pool's share rounded up).
    assert_eq!(xp(&r, hm), 378_852);
    // One at or above the line gets nothing: Kreia (6) has 380,830 in the save.
    let spot = location(&mut r, at);
    let kreia = object(&mut r, "SpawnAvailableNPC", &[Value::Int(6), spot]);
    assert_eq!(xp(&r, kreia), 380_830);
}

/// TransferInventory: the creature's own items (not what it wears) go to the party's
/// repository and its gold, components and chemicals are added to the party's.
#[test]
fn a_creature_made_available_gives_its_items_and_gold_to_the_party() {
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    let (player, ..) = trio(&r);
    // A creature of the module that carries something: two items from CreateItemOnObject and gold.
    let other = r.server.area.as_ref().unwrap().objects.values().find_map(|t| match t {
        Thing::Creature(c) if c.data.object.id.0 != player && !r.server.party.creatures.contains(&c.data.object.id.0) => Some(c.data.object.id.0),
        _ => None,
    });
    let other = other.expect("a creature of 201TEL that isn't the party's");
    let first = object(&mut r, "CreateItemOnObject", &[s("g_i_medeqpmnt01"), Value::Object(other), Value::Int(1)]);
    let second = object(&mut r, "CreateItemOnObject", &[s("g_i_medeqpmnt02"), Value::Object(other), Value::Int(1)]);
    if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(other)) {
        c.data.gold = 250;
    }
    let (items, gold) = {
        let c = &r.creature_of(other).unwrap().data;
        (c.inventory.iter().map(|i| i.object.id.0).collect::<Vec<_>>(), c.gold)
    };
    assert!(items.contains(&first) && items.contains(&second) && first != INVALID && second != INVALID, "{items:x?}");
    let (party_items, credits) = (r.server.party.items.len(), r.server.party.table.as_ref().unwrap().credits);
    assert_eq!(int(&mut r, "AddAvailableNPCByObject", &[Value::Int(10), Value::Object(other)]), 1);
    assert!(r.creature_of(other).unwrap().data.inventory.is_empty(), "its list is emptied");
    assert_eq!(r.server.party.items.len(), party_items + items.len(), "the items are the party's now");
    for id in &items {
        assert!(r.server.party.items.iter().any(|i| i.object.id.0 == *id), "item {id:x} in the party's repository");
    }
    assert_eq!(r.server.party.table.as_ref().unwrap().credits, credits + gold as i64, "its gold is added to the party's");
}

/// CServerExoApp::GetPlayerCreatureId is the game object of the player
/// the creature it controls (CSWParty::SetLeader's CSWSPlayer::SetGameObject), and
/// GetClientObjectByObjectId matches an id against that same object: with an NPC
/// leading, SetExperience's "can level up" message (0xb) goes to the NPC and not to the PC.
#[test]
fn the_level_up_message_goes_to_the_creature_the_player_controls() {
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    let (player, atton, _) = trio(&r);
    let level_up = |r: &Runner, from: usize| -> Vec<u32> {
        calls(r, from)
            .into_iter()
            .filter_map(|c| match c {
                Call::Feedback { creature, message: 0xb, .. } => Some(creature),
                _ => None,
            })
            .collect()
    };
    // The player leads: the PC (level 29, 435,000 for 30) crossing the line hears it, Atton
    // crossing his own (406,000) does not.
    call(&mut r, "SetXP", &[Value::Object(player), Value::Int(434_900)]);
    call(&mut r, "SetXP", &[Value::Object(atton), Value::Int(405_900)]);
    let log = r.server.party.calls.len();
    call(&mut r, "SetXP", &[Value::Object(player), Value::Int(435_100)]);
    call(&mut r, "SetXP", &[Value::Object(atton), Value::Int(406_100)]);
    assert_eq!(level_up(&r, log), [player]);

    // Atton leads: he is the player's creature and hears it; the PC no longer does.
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    r.server.party.controlled = Some(atton);
    call(&mut r, "SetXP", &[Value::Object(player), Value::Int(434_900)]);
    call(&mut r, "SetXP", &[Value::Object(atton), Value::Int(405_900)]);
    let log = r.server.party.calls.len();
    call(&mut r, "SetXP", &[Value::Object(player), Value::Int(435_100)]);
    call(&mut r, "SetXP", &[Value::Object(atton), Value::Int(406_100)]);
    assert_eq!(level_up(&r, log), [atton], "the controlled NPC hears it, the PC doesn't");
}

/// `party_max = 3` (`Party::max_members`): a third NPC joins the table, GetNextPC walks all
/// three, the standalone AddNPCToParty agrees with the sim's own, and a fourth is refused. Without
/// the layout the third is refused, as the game does.
#[test]
fn a_three_member_table_takes_a_third_npc_and_walks_all_three() {
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    let (_, atton, mira) = trio(&r);
    assert_eq!(int(&mut r, "AddAvailableNPCByTemplate", &[Value::Int(4), s("p_handmaiden")]), 1);
    let at = r.creature_of(r.server.party.creatures[0]).unwrap().data.object.position();
    let spot = location(&mut r, at);
    let hm = object(&mut r, "SpawnAvailableNPC", &[Value::Int(4), spot]);
    assert_eq!(int(&mut r, "AddPartyMember", &[Value::Int(4), Value::Object(hm)]), 0, "the game's layout: two at most");
    r.server.party.max_members = 3;
    assert_eq!(int(&mut r, "AddPartyMember", &[Value::Int(4), Value::Object(hm)]), 1);
    let members: Vec<i64> = r.server.party.table.as_ref().unwrap().members.iter().map(|m| m.npc).collect();
    assert_eq!(members, [0, 7, 4]);
    // GetFirstPC resets the cursor; GetNextPC answers each member's creature, then nothing.
    call(&mut r, "GetFirstPC", &[]);
    let walked: Vec<u32> = (0..4).map(|_| object(&mut r, "GetNextPC", &[])).collect();
    assert_eq!(walked, [atton, mira, hm, INVALID]);
    // The standalone function sees the same table: a fourth NPC (Bao-Dur, 3) is refused, a third
    // member who leaves can join again, through tsl-party over the sim's table (layout 3).
    let again = tsl_sim::party_world::run(&mut r, |w| {
        assert_eq!(tsl_party::max_members(w), 3);
        tsl_party::members::remove_npc_from_party(w, 4).and_then(|left| tsl_party::members::add_npc_to_party(w, 4, hm).map(|back| (left, back)))
    });
    assert_eq!(again, Ok((1, 1)));
    let members: Vec<i64> = r.server.party.table.as_ref().unwrap().members.iter().map(|m| m.npc).collect();
    assert_eq!(members, [0, 7, 4]);
}

/// `party_slots = 4` (`Party::max_slots`): the client's party takes a fourth character, with the
/// follow-leader action, where the game's three slots refuse him; a removal shifts the slots down.
#[test]
fn a_four_slot_client_party_takes_the_third_npc_and_follows() {
    let Some((mut r, _, _)) = loaded("201TEL") else { return };
    let (player, atton, mira) = trio(&r);
    assert_eq!(r.server.party.client_slots, [player, atton, mira], "three slots to begin with");
    assert_eq!(int(&mut r, "AddAvailableNPCByTemplate", &[Value::Int(4), s("p_handmaiden")]), 1);
    let at = r.creature_of(r.server.party.creatures[0]).unwrap().data.object.position();
    let spot = location(&mut r, at);
    let hm = object(&mut r, "SpawnAvailableNPC", &[Value::Int(4), spot]);
    r.server.party.max_members = 3;
    // The game's three slots are full: the member joins the table but has no slot.
    assert_eq!(int(&mut r, "AddPartyMember", &[Value::Int(4), Value::Object(hm)]), 1);
    assert_eq!(r.server.party.client_slots.len(), 3);
    assert!(!r.server.party.client_slots.contains(&hm));
    // With the fourth slot he takes it.
    assert_eq!(r.server.party.slot_cap(), 3);
    r.server.party.max_slots = 4;
    assert_eq!(r.server.party.slot_cap(), 4);
    assert!(r.client_add(hm));
    assert_eq!(r.server.party.client_slots, [player, atton, mira, hm]);
    assert_eq!(r.server.party.client_slots.len(), tsl_sim::party::SLOTS_FOUR);
    // A fifth is refused.
    assert_eq!(r.server.party.add_character(0x7fff_0001), None);
    // Mira leaves: the slots below move up, as shift does.
    assert!(r.server.party.remove_character(mira));
    assert_eq!(r.server.party.client_slots, [player, atton, hm]);
    // The leader rotation reaches slot 3 too.
    assert!(r.client_add(mira));
    assert_eq!(r.server.party.set_leader_slot(3), Some(mira));
    assert_eq!(r.server.party.client_slots[0], mira);
    assert_eq!(r.server.party.client_slots.len(), 4);
}

/// The formation's third offset is the sim's `third` (zero in the game's tables); InvertFormation
/// mirrors it as it mirrors the other two.
#[test]
fn the_formations_third_offset_mirrors_with_the_other_two() {
    let mut f = tsl_sim::party::Formation::default();
    assert_eq!(f.third, [0.0; 3]);
    f.third = [2.0, -1.0, 0.0];
    f.invert();
    assert_eq!(f.third, [-2.0, -1.0, 0.0]);
    assert_eq!(f.offsets[0][0], -1.5);
    f.invert();
    assert_eq!(f.third, [2.0, -1.0, 0.0]);
}

/// A module load's placement through the standalone CSWPartyTable::PositionParty on the
/// sim's party: 201TEL's party into 202TEL (the load places it with `Server::place_party`, whose
/// follower maths is `position::follower_spot`); the members are then thrown to the origin and
/// PositionParty is run as the standalone flow over `PartyWorld` (the client party's formation, the follow
/// data reset at the leader, ComputeSafeLocation within 10 m without the line test, the leader's
/// orientation, the follow positions ). They must stand where the load put them.
#[test]
fn a_module_load_is_placed_by_the_lifted_position_party() {
    let Some((mut r, _game, dir)) = loaded("201TEL") else { return };
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.server.enter_module_at(&dir, "202TEL", Some(b"from_201tel")).unwrap();
    r.scripts.clear();
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    let party = r.server.party.creatures.clone();
    assert_eq!(party.len(), 3, "the player and two members");
    let state = |r: &Runner, id: u32| {
        let c = r.server.area.as_ref().unwrap().creature(ObjectId(id)).unwrap();
        (c.data.object.position().map(f32::to_bits), c.data.object.orientation().map(f32::to_bits))
    };
    let placed: Vec<_> = party.iter().map(|&id| state(&r, id)).collect();
    for &id in &party[1..] {
        r.server.area.as_mut().unwrap().set_position(ObjectId(id), [0; 3], true);
    }
    assert_ne!(state(&r, party[1]).0, placed[1].0, "moved away");
    tsl_sim::party_world::position_party(&mut r).expect("the lift completes on the sim's party");
    for (i, &id) in party.iter().enumerate() {
        assert_eq!(state(&r, id).0, placed[i].0, "member {i} ({id:#x}) where the load placed it");
    }
    assert_eq!(state(&r, party[1]).1, placed[0].1, "facing the leader's way");
    assert_eq!(state(&r, party[2]).1, placed[0].1);
    let area = r.server.area.as_ref().unwrap();
    let xs: Vec<f32> = area.list.iter().filter_map(|id| area.get(*id)).map(|t| t.object().position()[0]).collect();
    assert!(xs.windows(2).all(|w| w[0] <= w[1]), "the area's list in x order after SetPosition's updates");
}
