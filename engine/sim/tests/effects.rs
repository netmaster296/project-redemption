//! The effect handlers that gate ApplyEffectToObject - instant damage, heal, link and the
//! visuals - run
//! over the arena save's creatures through tsl-world's rules view, with what they send and
//! schedule read back from the view's records (needs the install and the arena save; skipped
//! without them).

use std::path::PathBuf;

use tsl_rules::effect_list::apply_effect;
use tsl_rules::game_effect::GameEffect;
use tsl_sim::combat::with_view;
use tsl_sim::script::{Lenient, Runner};
use tsl_nwscript::vm::Value;
use tsl_sim::server::Server;
use tsl_world::{ObjectId, combat_view::CombatRecord, rules_view::RuleWrites};

const INVALID: u32 = 0x7f00_0000;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn arena() -> Option<Runner> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_ARENA_SAVE", "");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("SKIP: no install or arena save ({} / {}): this test did not run", game.display(), save.display());
        return None;
    }
    let server = Server::load_save(&game, &save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.queue_load_events();
    r.run_due_events(&mut lenient);
    tsl_sim::load::leader_change_begins(&mut r);
    tsl_sim::load::leader_set(&mut r);
    Some(r)
}

/// A creature outside the party with this many hit points or more.
fn victim(r: &Runner, hp: u32) -> u32 {
    r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).find(|&id| r.creature_of(id).is_some_and(|c| c.data.party_member == 0 && c.data.object.current_hp >= hp)).expect("a creature to hurt")
}

fn hit_points(r: &Runner, id: u32) -> i32 {
    r.creature_of(id).unwrap().data.object.current_hp as i32
}

/// A damage effect as EffectDamage makes it (21 integers, the amount in the slot of its type
/// and in 14, 1000 in 16, the type in 17).
fn damage_effect(r: &mut Runner, creator: u32, amount: i32, slot: usize, flags: i32) -> GameEffect {
    let mut e = GameEffect::constructed(1, &mut r.server.effect_counter);
    e.kind = 38;
    e.subtype = 8;
    e.creator = creator;
    e.count = 21;
    let mut ints = vec![0; 21];
    ints[..15].fill(-1);
    e.ints = Some(ints);
    for (i, v) in [(slot, amount), (14, amount), (16, 1000), (17, flags), (18, 0)] {
        e.set_int(i, v);
    }
    e
}

fn plain_effect(r: &mut Runner, kind: u16, creator: u32, ints: &[(usize, i32)]) -> GameEffect {
    let mut e = GameEffect::constructed(1, &mut r.server.effect_counter);
    e.kind = kind;
    e.creator = creator;
    for &(i, v) in ints {
        e.set_int(i, v);
    }
    e
}

/// Applies the effect to the creature as ApplyEffectToObject does (ApplyEffect(effect, 0, 1)),
/// returning what the view recorded.
fn apply(r: &mut Runner, target: u32, e: GameEffect) -> (CombatRecord, RuleWrites) {
    let mut observer = Lenient::new(&r.scripts.defs);
    let seen = with_view(r, &mut observer, |v| {
        let handle = v.add_loose(e);
        apply_effect(v, ObjectId(target), handle, 0, 1).expect("the handler runs");
        (v.combat.clone(), v.writes.clone())
    });
    seen.expect("a view")
}

#[test]
fn damage_goes_through_the_handler() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r, 20);
    let before = hit_points(&r, target);
    let effects_before = r.creature_of(target).unwrap().data.effects.len();
    let e = damage_effect(&mut r, player, 6, 3, 8);
    let (combat, _) = apply(&mut r, target, e);
    let lost = before - hit_points(&r, target);
    assert!((1..=6).contains(&lost), "{before} -> {}", hit_points(&r, target));
    // Not kept: the list is as it was.
    assert_eq!(r.creature_of(target).unwrap().data.effects.len(), effects_before);
    // The creator is the last damager and hostile actor; the OnDamaged script (slot 4) runs; the
    // creature's last damage per slot is the total in every slot the effect used.
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_DAMAGER), player);
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_HOSTILE), player);
    assert_eq!(combat.scripts, vec![(ObjectId(target), 4)]);
    let fields = &r.creature_of(target).unwrap().data.effect_fields;
    assert!(fields.last_damage.iter().all(|&d| d == -1 || d == lost), "{:?}", fields.last_damage);
    assert_eq!(fields.last_damage[14], lost);
    // The player was the creator: the client is noted of the damage dealt (not the hit points'
    // own note), and the combat message goes to the target's faction with the creator.
    assert_eq!(combat.client_notes, vec![(target | 0x8000_0000, 0, lost)]);
    let (who, message, mode) = &combat.combat_messages[0];
    assert_eq!((*who, *mode), (ObjectId(target), 0));
    assert_eq!(message.objects, vec![player, target]);
    assert_eq!(message.ints[14] as i32, lost);
}

/// `apply` with these creatures standing for guests' (server ids): the view then records the
/// notes the combat code gives for them (co-op, `coop_guest_combat`).
fn apply_for_guests(r: &mut Runner, target: u32, e: GameEffect, guests: &[u32]) -> CombatRecord {
    let mut observer = Lenient::new(&r.scripts.defs);
    with_view(r, &mut observer, |v| {
        v.combat.guest_creatures = guests.to_vec();
        let handle = v.add_loose(e);
        apply_effect(v, ObjectId(target), handle, 0, 1).expect("the handler runs");
        v.combat.clone()
    })
    .expect("a view")
}

/// The game's server calls the floating damage number into its own client for the host's player
/// creature only; a guest's creature gets the same notes through `guest_note`: the number over
/// the target it hit, over itself when it is hit, and once when it hurts itself.
#[test]
fn a_guests_creature_is_noted_of_the_damage_it_deals_and_takes() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let guest = r.server.party.creatures[1];
    assert_ne!(player, guest);
    let target = victim(&r, 20);
    // Dealt: the guest hits the victim. The number floats over the victim; the host's client is not noted
    // (the creator is not its player).
    let before = hit_points(&r, target);
    let e = damage_effect(&mut r, guest, 6, 3, 8);
    let combat = apply_for_guests(&mut r, target, e, &[guest]);
    let lost = before - hit_points(&r, target);
    assert!(lost >= 1);
    assert_eq!(combat.guest_notes, vec![(guest, target | 0x8000_0000, 0, lost)]);
    assert!(combat.client_notes.is_empty());
    // Taken: the victim hits the guest. The number floats over the guest's creature.
    let before = hit_points(&r, guest);
    let e = damage_effect(&mut r, target, 5, 3, 8);
    let combat = apply_for_guests(&mut r, guest, e, &[guest]);
    let lost = before - hit_points(&r, guest);
    assert!(lost >= 1);
    assert_eq!(combat.guest_notes, vec![(guest, guest | 0x8000_0000, 0, lost)]);
    assert!(combat.client_notes.is_empty());
    // Hurt by nobody (no creator object): the same number.
    let before = hit_points(&r, guest);
    let e = damage_effect(&mut r, INVALID, 4, 3, 8);
    let combat = apply_for_guests(&mut r, guest, e, &[guest]);
    let lost = before - hit_points(&r, guest);
    assert_eq!(combat.guest_notes, vec![(guest, guest | 0x8000_0000, 0, lost)]);
    // A creature hurting itself (a grenade at its own feet): one number, not two.
    let before = hit_points(&r, guest);
    let e = damage_effect(&mut r, guest, 3, 3, 8);
    let combat = apply_for_guests(&mut r, guest, e, &[guest]);
    let lost = before - hit_points(&r, guest);
    assert_eq!(combat.guest_notes, vec![(guest, guest | 0x8000_0000, 0, lost)]);
    // The host's own rule is as it was: its player deals the damage, its client is noted and the
    // guest is not (the target is not the guest's creature, the creator is not the guest).
    let before = hit_points(&r, target);
    let e = damage_effect(&mut r, player, 6, 3, 8);
    let combat = apply_for_guests(&mut r, target, e, &[guest]);
    let lost = before - hit_points(&r, target);
    assert_eq!(combat.client_notes, vec![(target | 0x8000_0000, 0, lost)]);
    assert!(combat.guest_notes.is_empty(), "{:?}", combat.guest_notes);
    // With no guest in nothing is recorded, whoever deals the damage.
    let e = damage_effect(&mut r, guest, 6, 3, 8);
    let combat = apply_for_guests(&mut r, target, e, &[]);
    assert!(combat.guest_notes.is_empty());
}

/// A heal on a guest's creature is noted to it as the host's client is noted of a heal on its party.
#[test]
fn a_guests_creature_is_noted_of_a_heal() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let guest = r.server.party.creatures[1];
    let e = damage_effect(&mut r, INVALID, 9, 3, 8);
    apply_for_guests(&mut r, guest, e, &[]);
    let hurt = hit_points(&r, guest);
    let e = plain_effect(&mut r, 39, player, &[(0, 4), (1, 0), (2, 0)]);
    let combat = apply_for_guests(&mut r, guest, e, &[guest]);
    let healed = hit_points(&r, guest) - hurt;
    assert!(healed >= 1);
    assert_eq!(combat.guest_notes, vec![(guest, guest | 0x8000_0000, 1, healed)]);
    // Not a guest's creature: no note.
    let e = damage_effect(&mut r, INVALID, 9, 3, 8);
    apply_for_guests(&mut r, guest, e, &[]);
    let e = plain_effect(&mut r, 39, player, &[(0, 4), (1, 0), (2, 0)]);
    let combat = apply_for_guests(&mut r, guest, e, &[player]);
    assert!(combat.guest_notes.is_empty());
}

#[test]
fn damage_that_cannot_hurt_is_dropped_early() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r, 20);
    let before = hit_points(&r, target);
    // A total of 0 on a creature that isn't plot: answered 1 before anything happens.
    let e = damage_effect(&mut r, player, 0, 3, 8);
    let (combat, _) = apply(&mut r, target, e);
    assert_eq!(hit_points(&r, target), before);
    assert!(combat.scripts.is_empty() && combat.combat_messages.is_empty());
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_HOSTILE), 0);
    // A plot creature takes nothing (every used slot becomes 0) but the effect still lands.
    creature_mut(&mut r, target).object.plot = 1;
    let e = damage_effect(&mut r, player, 9, 3, 8);
    let (combat, _) = apply(&mut r, target, e);
    assert_eq!(hit_points(&r, target), before);
    // SetLastHostileActor forgets the actor of a plot object.
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_HOSTILE), INVALID);
    let message = &combat.combat_messages[0].1;
    assert!(message.ints.iter().all(|&i| i == 0 || i as i32 == -1), "{:?}", message.ints);
}

#[test]
fn damage_without_a_creator_object_sends_the_short_message() {
    let Some(mut r) = arena() else { return };
    let target = victim(&r, 20);
    let e = damage_effect(&mut r, INVALID, 3, 3, 8);
    let (combat, _) = apply(&mut r, target, e);
    let (who, message, mode) = &combat.combat_messages[0];
    assert_eq!((*who, *mode), (ObjectId(target), 1));
    assert_eq!(message.objects, vec![target]);
    // Nobody was the creator: no client note of damage dealt.
    assert!(combat.client_notes.is_empty());
}

#[test]
fn heal_stops_at_the_maximum_and_tells_the_creator() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r, 20);
    // Hurt it first.
    let e = damage_effect(&mut r, INVALID, 5, 3, 8);
    apply(&mut r, target, e);
    let hurt = hit_points(&r, target);
    let max = max_hit_points(&mut r, target);
    let e = plain_effect(&mut r, 39, player, &[(0, 1000), (1, 0), (2, 0)]);
    let (combat, _) = apply(&mut r, target, e);
    let healed = hit_points(&r, target);
    assert!(healed > hurt);
    assert_eq!(healed, max, "a heal of 1000 stops at the maximum");
    // Feedback 0x97 to the creature (and a copy to the creator, another creature), carrying the
    // amount that fit.
    let amount = (healed - hurt) as u32;
    let sends: Vec<(ObjectId, u16, u32)> = combat.sends.iter().map(|(c, m, d)| (*c, *m, d.as_ref().map_or(0, |d| d.ints[0]))).collect();
    assert_eq!(sends, vec![(ObjectId(target), 0x97, amount), (ObjectId(player), 0x97, amount)]);
    // A silent heal sends nothing.
    let e = damage_effect(&mut r, INVALID, 5, 3, 8);
    apply(&mut r, target, e);
    let e = plain_effect(&mut r, 39, player, &[(0, 2), (1, 0), (2, 1)]);
    let (combat, _) = apply(&mut r, target, e);
    assert!(combat.sends.is_empty());
}

#[test]
fn force_point_heal_folds_the_bonus_in() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let c = creature_mut(&mut r, player);
    c.stats.rules.current_force_points = 2;
    c.stats.rules.force_points_bonus = 1;
    let e = plain_effect(&mut r, 39, player, &[(0, 3), (1, 0x36), (2, 0)]);
    let (combat, _) = apply(&mut r, player, e);
    // The sum of the two (3) plus the amount, cut to the maximum: holds it all.
    let now = r.creature_of(player).unwrap().data.stats.rules.current_force_points;
    assert!(now == 6 || now == tsl_world_max_force(&mut r, player) as i16, "{now}");
    assert_eq!(combat.sends.len(), 1);
    assert_eq!(combat.sends[0].1, 0xe4);
}

#[test]
fn link_applies_its_children_one_by_one() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r, 20);
    let mut attack = plain_effect(&mut r, 0x0a, player, &[(0, 2)]);
    attack.subtype = 2;
    let mut armor = plain_effect(&mut r, 0x30, player, &[(0, 1), (1, 3)]);
    armor.subtype = 2;
    let mut link = plain_effect(&mut r, 40, player, &[]);
    link.subtype = 2;
    link.links = [Some(Box::new(attack)), Some(Box::new(armor))];
    let id = link.id;
    apply(&mut r, target, link);
    let list = &r.creature_of(target).unwrap().data.effects;
    let kinds: Vec<u16> = list.iter().map(|e| e.kind).collect();
    assert!(kinds.contains(&0x0a) && kinds.contains(&0x30) && !kinds.contains(&40), "{kinds:?}");
    // UpdateLinked: the children take the link's id.
    assert!(list.iter().filter(|e| e.kind == 0x0a || e.kind == 0x30).all(|e| e.id == id));
}

#[test]
fn visual_effects_are_sent_or_kept() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r, 20);
    // An instant visual is sent to the client and not kept.
    let e = plain_effect(&mut r, 30, player, &[(0, 1000), (1, 0), (2, 0)]);
    let (_, writes) = apply(&mut r, target, e);
    assert!(r.creature_of(target).unwrap().data.effects.iter().all(|e| e.kind != 30));
    assert!(writes.client_visuals.len() <= 1);
    if let Some((o, v)) = writes.client_visuals.first() {
        assert_eq!(*o, ObjectId(target));
        assert_eq!((v.visual, v.from, v.target), (1000, target, player));
    }
}

fn creature_mut(r: &mut Runner, id: u32) -> &mut tsl_world::Creature {
    match r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
        Some(tsl_sim::area::Thing::Creature(c)) => &mut c.data,
        _ => panic!("{id:#x} is not a creature"),
    }
}

fn max_hit_points(r: &mut Runner, c: u32) -> i32 {
    let mut observer = Lenient::new(&r.scripts.defs);
    with_view(r, &mut observer, |v| tsl_combat::Fields::object_max_hit_points(v, ObjectId(c)).unwrap() as i32).unwrap()
}

fn tsl_world_max_force(r: &mut Runner, c: u32) -> i32 {
    let mut observer = Lenient::new(&r.scripts.defs);
    with_view(r, &mut observer, |v| tsl_rules::creature::max_force_points(v, ObjectId(c)).unwrap() as i32).unwrap()
}

#[test]
fn damage_reacts_and_worked_out_damage_skips_the_virtuals() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r, 30);
    // A hit with slots 7 and 9 unused: the hit reaction (0x283e) is the creature's animation.
    let e = damage_effect(&mut r, player, 4, 3, 8);
    let (combat, _) = apply(&mut r, target, e);
    assert_eq!(combat.animations, vec![(ObjectId(target), 0x283e)]);
    // The same damage already worked out by the attack (integer 19): no virtuals, no reaction,
    // the slots as they came; the shields' integer (20) clear.
    let mut e = damage_effect(&mut r, player, 4, 3, 8);
    e.set_int(19, 1);
    let before = hit_points(&r, target);
    let (combat, _) = apply(&mut r, target, e);
    assert!(combat.animations.is_empty());
    assert_eq!(hit_points(&r, target), before - 4);
    let fields = &r.creature_of(target).unwrap().data.effect_fields;
    assert_eq!((fields.last_damage[3], fields.last_damage[14], fields.last_damage[7]), (4, 4, -1));
    // Integer 21 (past the 21 integers EffectDamage makes) silences the combat message.
    let mut e = damage_effect(&mut r, player, 4, 3, 8);
    e.count = 22;
    e.ints.as_mut().unwrap().push(1);
    let (combat, _) = apply(&mut r, target, e);
    assert!(combat.combat_messages.is_empty());
}

#[test]
fn the_party_leader_does_not_run_its_damaged_script_and_a_kill_applies_death() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    // The leader (the first of the party) is hurt: no OnDamaged script.
    let hp = hit_points(&r, player);
    let e = damage_effect(&mut r, INVALID, 1, 3, 8);
    let (combat, _) = apply(&mut r, player, e);
    assert!(combat.scripts.is_empty(), "{:?}", combat.scripts);
    assert!(hit_points(&r, player) <= hp);
    // A creature hurt past its hit points is killed by the death handler (tsl-combat's `death`):
    // the effect isn't kept (the tests below check what it does).
    let target = victim(&r, 5);
    let hp = hit_points(&r, target);
    let e = damage_effect(&mut r, player, hp + 50, 3, 8);
    apply(&mut r, target, e);
    assert!(hit_points(&r, target) < 1);
    assert!(r.creature_of(target).unwrap().data.effects.iter().all(|e| e.kind != 19), "the death effect isn't kept");
}

/// A creature of the arena outside the party with a death script (k_def_death01).
fn mortal(r: &Runner) -> u32 {
    r.server
        .area
        .as_ref()
        .unwrap()
        .list
        .iter()
        .map(|id| id.0)
        .find(|&id| r.creature_of(id).is_some_and(|c| c.data.party_member == 0 && c.data.scripts[10] == b"k_def_death01" && c.data.object.current_hp > 5))
        .expect("a creature with an OnDeath script")
}

#[test]
fn the_death_handler_ends_the_creature() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = mortal(&r);
    let hp = hit_points(&r, target);
    // Two effects on the creature: a temporary one (a death removes it) and an equipped one
    // (kept: duration type 4).
    let mut temporary = plain_effect(&mut r, 3, INVALID, &[(0, 2)]);
    temporary.subtype = 1;
    let mut equipped = plain_effect(&mut r, 3, INVALID, &[(0, 3)]);
    equipped.subtype = 4;
    for e in [temporary, equipped] {
        apply(&mut r, target, e);
    }
    let before = r.creature_of(target).unwrap().data.effects.len();
    assert!(before >= 2);
    let e = damage_effect(&mut r, player, hp + 3, 3, 8);
    let (combat, _) = apply(&mut r, target, e);
    let c = r.creature_of(target).unwrap();
    // Dead at -11, the AI state word cleared, the killer; the death effect isn't kept and
    // neither is the temporary one; the equipped one stays.
    assert_eq!(c.data.object.current_hp as i32, -11);
    assert_eq!(c.data.effect_fields.ai_state, 0);
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_combat::creature_field::LAST_KILLER), player);
    assert!(c.data.effects.iter().all(|e| e.kind != 19));
    assert!(c.data.effects.iter().all(|e| e.subtype & 7 == 4 || e.subtype & 7 == 3), "{:?}", c.data.effects.iter().map(|e| (e.kind, e.subtype)).collect::<Vec<_>>());
    assert!(c.data.effects.iter().any(|e| e.subtype & 7 == 4), "the equipped effect is kept");
    // What it asked of the rest of the server: the actions cleared (combat too), the experience,
    // the faction, the OnDeath script, the animation, the voice chat.
    assert_eq!(combat.cleared_actions, vec![(ObjectId(target), 1)]);
    assert_eq!(combat.temp_killed, vec![ObjectId(target)]);
    assert_eq!(combat.kill_experience, vec![ObjectId(target)]);
    assert_eq!(combat.faction_members, vec![(ObjectId(target), 0)]);
    assert!(combat.scripts.contains(&(ObjectId(target), 10)), "{:?}", combat.scripts);
    assert_eq!(combat.voice_chats, vec![(ObjectId(target), 0x10)]);
    assert!(combat.animations.contains(&(ObjectId(target), 10000)), "{:?}", combat.animations);
    // The ambient state the death picked (3 or 4: SetAmbientAnimationState) is the creature's, and
    // the pause it asked for became that form's animation (0x2718 or 0x2716: CSWSCreature::
    // SetAnimation's first rule), which the client's dead gate lets through.
    assert!(matches!(c.data.ambient_animation, 3 | 4), "{}", c.data.ambient_animation);
    assert!(matches!(c.data.object.animation, 0x2716 | 0x2718), "{:#x}", c.data.object.animation);
    // Its destruction is queued from the killer.
    let destroy: Vec<_> = combat.events.iter().filter(|e| e.kind == 11).collect();
    assert_eq!(destroy.len(), 1, "{:?}", combat.events);
    assert_eq!((destroy[0].caller, destroy[0].object, destroy[0].days), (player, target, 0));
    assert!(destroy[0].ms >= 1000);
}

#[test]
fn a_creature_dies_once() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = mortal(&r);
    let hp = hit_points(&r, target);
    let e = damage_effect(&mut r, player, hp + 3, 3, 8);
    apply(&mut r, target, e);
    // A second death does no more than unlock the creature and clear its actions: no script,
    // no destruction, and the hit points stay.
    let death = plain_effect(&mut r, 19, player, &[(1, 1)]);
    let (combat, _) = apply(&mut r, target, death);
    assert_eq!(hit_points(&r, target), -11);
    assert_eq!(combat.cleared_actions, vec![(ObjectId(target), 1)]);
    assert!(combat.scripts.is_empty() && combat.events.is_empty() && combat.voice_chats.is_empty() && combat.kill_experience.is_empty());
}

#[test]
fn plot_and_never_below_one_creatures_survive_a_death() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = mortal(&r);
    let hp = hit_points(&r, target);
    creature_mut(&mut r, target).object.plot = 1;
    let death = plain_effect(&mut r, 19, player, &[(1, 1)]);
    let (combat, _) = apply(&mut r, target, death);
    assert_eq!(hit_points(&r, target), hp);
    assert!(combat.cleared_actions.is_empty());
    creature_mut(&mut r, target).object.plot = 0;
    creature_mut(&mut r, target).object.min_one_hp = 1;
    let death = plain_effect(&mut r, 19, player, &[(1, 1)]);
    let (combat, _) = apply(&mut r, target, death);
    // The hit points are set to 1 (the minimum rule), and nothing else happens.
    assert_eq!(hit_points(&r, target), 1);
    assert!(combat.cleared_actions.is_empty() && combat.scripts.is_empty());
}

#[test]
fn a_party_member_at_no_hit_points_signals_the_module() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let companion = r.server.party.creatures[1];
    creature_mut(&mut r, companion).party_member = 1;
    r.server.module.id = 0x1234;
    let death = plain_effect(&mut r, 19, player, &[(1, 1)]);
    let (combat, _) = apply(&mut r, companion, death);
    // Hit points -11: a script event (type 10) to the module from the creature, now.
    assert_eq!(hit_points(&r, companion), -11);
    let signals: Vec<_> = combat.events.iter().filter(|e| e.kind == 10).collect();
    assert_eq!(signals.len(), 1, "{:?}", combat.events);
    assert_eq!((signals[0].caller, signals[0].object, signals[0].ms), (companion, 0x1234, 0));
    assert!(matches!(signals[0].data, tsl_world::combat_view::RecordedData::ScriptEvent(10)));
    // No destruction, no faction change for a party member.
    assert!(combat.events.iter().all(|e| e.kind != 11) && combat.faction_members.is_empty());
}

/// Watches the scripts a run starts (and answers what the simulation doesn't model with empty
/// values, like the other tests).
struct Recorder {
    lenient: Lenient,
    runs: Vec<(String, u32)>,
}

impl tsl_sim::script::Observer for Recorder {
    fn run_started(&mut self, run: &tsl_sim::script::RunInfo) {
        self.runs.push((run.script.clone(), run.self_object));
    }
    fn call(&mut self, routine: u16, name: &str, args: &[tsl_nwscript::vm::Value], ours: tsl_sim::script::Answer) -> tsl_sim::script::Answer {
        self.lenient.call(routine, name, args, ours)
    }
}

#[test]
fn a_kill_in_the_simulation_runs_the_on_death_script_and_destroys_the_body() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = mortal(&r);
    let hp = hit_points(&r, target);
    let mut recorder = Recorder { lenient: Lenient::new(&r.scripts.defs), runs: Vec::new() };
    let e = damage_effect(&mut r, player, hp + 3, 3, 8);
    tsl_sim::combat::apply_effect_event(&mut r, player, target, e, &mut recorder);
    // The OnDeath script ran with the creature as its owner; no death effect stays in its list.
    assert!(recorder.runs.contains(&("k_def_death01".to_string(), target)), "{:?}", recorder.runs);
    assert_eq!(hit_points(&r, target), -11);
    assert!(r.creature_of(target).unwrap().data.effects.iter().all(|e| e.kind != 19));
    // Out of combat, and its destruction is on the event queue: delivered, the body is gone.
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_combat::creature_field::IN_COMBAT), 0);
    assert!(r.server.events.events.iter().any(|e| e.kind == tsl_sim::events::kind::DESTROY_OBJECT && e.object == target));
    for _ in 0..600 {
        r.frame(33_000, &mut recorder);
        if r.creature_of(target).is_none() {
            break;
        }
    }
    assert!(r.creature_of(target).is_none(), "the body is destroyed after its delay");
}

fn last_hostile(r: &mut Runner, of: u32) -> Option<Value> {
    tsl_sim::combat::answer(r, "GetLastHostileActor", &[of])
}

#[test]
fn last_hostile_actor_is_left_to_the_game_while_never_written() {
    let Some(mut r) = arena() else { return };
    let target = victim(&r, 1);
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_HOSTILE), 0);
    assert_eq!(last_hostile(&mut r, target), None);
    // OBJECT_INVALID and an object that doesn't exist.
    assert_eq!(last_hostile(&mut r, INVALID), Some(Value::Object(INVALID)));
    assert_eq!(last_hostile(&mut r, 0x1234_5678), Some(Value::Object(INVALID)));
    // A subject that isn't a creature (the area) is left to the game.
    let area = r.server.area_id();
    assert_eq!(last_hostile(&mut r, area), None);
}

#[test]
fn last_hostile_actor_answers_the_recorded_creature_until_it_dies() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r, 20);
    let e = damage_effect(&mut r, player, 3, 3, 8);
    apply(&mut r, target, e);
    assert_eq!(last_hostile(&mut r, target), Some(Value::Object(player)));
    // The record survives the read.
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_HOSTILE), player);
    // The actor dies: the read forgets it (the field is cleared, then stays invalid).
    creature_mut(&mut r, player).object.current_hp = 0;
    creature_mut(&mut r, player).current_hit_points_read = 0;
    assert_eq!(last_hostile(&mut r, target), Some(Value::Object(INVALID)));
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_HOSTILE), INVALID);
    creature_mut(&mut r, player).object.current_hp = 10;
    creature_mut(&mut r, player).current_hit_points_read = 10;
    assert_eq!(last_hostile(&mut r, target), Some(Value::Object(INVALID)));
}

#[test]
fn last_hostile_actor_forgets_a_destroyed_actor_and_a_plot_subject() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r, 20);
    let e = damage_effect(&mut r, player, 3, 3, 8);
    apply(&mut r, target, e);
    r.destroy(player);
    assert_eq!(last_hostile(&mut r, target), Some(Value::Object(INVALID)));
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_HOSTILE), INVALID);
    // Plot (exactly 1) clears a live record.
    let other = r.server.party.creatures[1];
    let target = victim(&r, 20);
    let e = damage_effect(&mut r, other, 3, 3, 8);
    apply(&mut r, target, e);
    creature_mut(&mut r, target).object.plot = 1;
    assert_eq!(last_hostile(&mut r, target), Some(Value::Object(INVALID)));
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_HOSTILE), INVALID);
}

#[test]
fn last_hostile_actor_leaves_a_non_creature_actor_unmodelled() {
    let Some(mut r) = arena() else { return };
    let target = victim(&r, 20);
    let thing = r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).find(|&id| r.creature_of(id).is_none() && r.object_kind(id).is_some()).expect("a non-creature object");
    // A stored area of effect (or any other kind of object) isn't resolved.
    let fields = &mut creature_mut(&mut r, target).combat_round.creature_fields;
    fields.retain(|f| f.0 != tsl_sim::combat::LAST_HOSTILE.0);
    fields.push((tsl_sim::combat::LAST_HOSTILE.0, thing));
    assert_eq!(last_hostile(&mut r, target), None);
}

#[test]
fn the_attack_hostile_spell_and_disturbance_writers_go_through_the_setter() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r, 20);
    let mut observer = Lenient::new(&r.scripts.defs);
    // A living creature of another faction is recorded...
    tsl_sim::combat::record_hostile_actor(&mut r, target, player, &mut observer);
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_HOSTILE), player);
    assert_eq!(last_hostile(&mut r, target), Some(Value::Object(player)));
    // ...a dead one is stored as OBJECT_INVALID, a missing one changes nothing...
    creature_mut(&mut r, player).current_hit_points_read = 0;
    creature_mut(&mut r, player).object.current_hp = 0;
    tsl_sim::combat::record_hostile_actor(&mut r, target, player, &mut observer);
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_HOSTILE), INVALID);
    tsl_sim::combat::record_hostile_actor(&mut r, target, 0x1234_5678, &mut observer);
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_HOSTILE), INVALID);
    // ...and the creature itself is recorded as itself.
    creature_mut(&mut r, player).current_hit_points_read = 10;
    creature_mut(&mut r, player).object.current_hp = 10;
    tsl_sim::combat::record_hostile_actor(&mut r, target, target, &mut observer);
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_HOSTILE), INVALID);
    // The melee-attacked event goes the same way (the attacker is the last attacker too).
    tsl_sim::combat::attacked_event(&mut r, player, target, &mut observer);
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_ATTACKER), player);
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_HOSTILE), player);
}
