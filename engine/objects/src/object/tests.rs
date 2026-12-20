use super::*;
use crate::actions::{ActionNode, Value, param};

struct Env {
    table: GameObjectArray<u32>,
    me: u32,
    time: (u32, u32),
}

impl Lifecycle<u32> for Env {
    fn objects(&mut self) -> &mut GameObjectArray<u32> {
        &mut self.table
    }
    fn handle(&self) -> u32 {
        self.me
    }
    fn world_time(&mut self) -> (u32, u32) {
        self.time
    }
}

fn env() -> Env {
    Env { table: GameObjectArray::new(1), me: 0xabc0, time: (12, 3456) }
}

fn made(id: u32, player: bool) -> (SwsObject<u32>, Env) {
    let mut e = env();
    let left = Leftovers { dirty: 0xffff_fff0, words: std::array::from_fn(|i| 0xcd00 + i as u32) };
    let o = SwsObject::construct(&mut e, kind::PLACEABLE, id, player, left).unwrap();
    (o, e)
}

#[test]
fn the_constructor_s_fields() {
    let (o, e) = made(INVALID, false);
    assert_eq!((o.vtable, o.id, o.kind), (VTABLE, 0, kind::PLACEABLE), "OBJECT_INVALID takes the table's next id");
    assert_eq!(e.table.get_game_object(0), Ok((0, Some(0xabc0))));
    assert_eq!((o.name.strref, o.tag.as_slice(), o.portrait, o.portrait_id), (u32::MAX, &b""[..], [0; 16], 0xffff));
    assert_eq!((o.position, o.orientation), ([0; 3], [ONE, 0, 0]));
    assert_eq!(o.dirty, 0, "SetOrientation's flag 2 is cleared by the memset");
    assert_eq!((o.current_hp, o.max_hp, o.bonus_hp, o.commandable, o.area, o.animation, o.animation_speed), (1, 1, 0, 1, INVALID, 10000, ONE));
    assert_eq!((o.f58, o.f78, o.f7c, o.f170, o.f200, o.f1e4, o.f250, o.f248), (0x2711, u32::MAX, 0xff, u32::MAX, u32::MAX, u32::MAX, 3, 1));
    assert_eq!([o.f54, o.f178, o.last_hostile, o.f180, o.f184, o.f188, o.f194, o.f198, o.f1a0, o.f1e0, o.f1fc], [INVALID; 11]);
    assert_eq!((o.immunities, o.last_damage), (Some([0; 15]), Some([-1; 15])));
    assert_eq!(o.made_at, (12, 3456));
    assert_eq!((o.f68, o.f84, o.left.words[0]), (0xcd04, 0xcd07, 0xcd00), "the fields it never writes keep the block's leftovers");
    assert_eq!(o.groups, Groups::default());
    let s = o.scalars();
    assert!(s.windows(2).all(|w| w[0].0 < w[1].0), "each offset once, in order");
    assert_eq!(s.iter().find(|f| f.0 == 0x224), Some(&(0x224, 4, 0)));
    // An id asked for keeps it, and a player character counts down.
    let (o, e) = made(0x55, false);
    assert_eq!((o.id, e.table.ids.next_object[0]), (0x55, 0x56));
    let (o, _) = made(INVALID, true);
    assert_eq!(o.id, 0x7fff_ffff);
}

/// SetPosition's world: whether there's an area, and what was asked.
#[derive(Default)]
struct Where {
    area: bool,
    asked: Vec<&'static str>,
}

impl PositionWorld for Where {
    fn area(&mut self, _: u32) -> bool {
        self.asked.push("GetArea");
        self.area
    }
    fn is_creature(&mut self) -> bool {
        self.asked.push("AsSWSCreature");
        false
    }
    fn moved_in_area(&mut self) {
        self.asked.push("internal");
    }
}

#[test]
fn setting_the_position() {
    let (mut o, _) = made(INVALID, false);
    let mut w = Where::default();
    o.set_position(&mut w, [0x8000_0000, 0, 0], 1, 0, 0);
    assert!(w.asked.is_empty() && o.dirty == 0 && o.position == [0; 3], "-0.0 is the same position: nothing at all");
    o.set_position(&mut w, [ONE, 0, 0], 0, 0, 1);
    assert_eq!((o.dirty, o.position[0], w.asked.as_slice()), (0, ONE, &["GetArea"][..]), "quiet: no flag; no update: GetArea only");
    w.area = true;
    o.set_position(&mut w, [0, ONE, 0], 1, 0, 0);
    assert_eq!(o.dirty, 2);
    assert_eq!(w.asked, ["GetArea", "GetArea", "AsSWSCreature", "internal"]);
    // A NaN is never the same position.
    let nan = [0x7fc0_0000, 0, 0];
    o.set_position(&mut NoArea, nan, 0, 0, 0);
    o.dirty = 0;
    o.set_position(&mut NoArea, nan, 0, 0, 0);
    assert_eq!(o.dirty, 2);
}

#[test]
fn dirty_flags_past_31_land_in_the_next_dwords() {
    let (mut o, _) = made(INVALID, false);
    o.set_dirty_flag(3);
    o.set_dirty_flag(33);
    assert_eq!((o.dirty, o.f228), (8, 2));
    assert!(o.is_dirty_flag_set(33) && !o.is_dirty_flag_set(1));
    o.clear_dirty_flag(3);
    assert_eq!(o.dirty, 0);
    o.set_orientation([0, ONE, 0]);
    o.set_animation(7);
    assert_eq!((o.dirty, o.animation), (0b101, 7));
}

#[test]
fn hit_points() {
    let (mut o, _) = made(INVALID, false);
    o.current_hp = 0x0001_0005;
    o.bonus_hp = 3;
    o.max_hp = 0x0002_0009;
    assert_eq!((o.current_hit_points(1), o.current_hit_points(0), o.max_hit_points(1)), (5, 0x0001_0008, 9));
}

struct Level {
    creature: bool,
    current: i16,
    max: i16,
    asked: Vec<&'static str>,
}

impl DamageLevelWorld for Level {
    fn is_creature(&mut self) -> bool {
        self.creature
    }
    fn max_hit_points(&mut self) -> i16 {
        self.asked.push("max");
        self.max
    }
    fn current_hit_points(&mut self) -> i16 {
        self.asked.push("current");
        self.current
    }
}

#[test]
fn the_damage_level() {
    let level = |current: i16, max: i16| damage_level(&mut Level { creature: false, current, max, asked: Vec::new() });
    // 19/20 is 0.95 exactly as a double, but the float 0.95 is 0.949999988: still level 0.
    assert_eq!(level(19, 20), 0);
    assert_eq!(level(100, 100), 0);
    assert_eq!(level(94, 100), 1);
    assert_eq!(level(75, 100), 1);
    assert_eq!(level(74, 100), 2);
    assert_eq!(level(1, 2), 2);
    assert_eq!(level(1, 4), 3);
    assert_eq!(level(1, 100), 4);
    assert_eq!(level(0, 100), 5);
    assert_eq!(level(-5, 100), 5);
    assert_eq!(level(0, 0), 4, "0/0 is a NaN: below every test, then C0 and C3 both set");
    assert_eq!(level(1, 0), 0, "1/0 is infinity");
    assert_eq!(level(-1, 0), 5);
    let mut w = Level { creature: true, current: 1, max: 2, asked: Vec::new() };
    damage_level(&mut w);
    assert_eq!(w.asked, ["max", "current"], "a creature's maximum is asked first");
    let mut w = Level { creature: false, current: 1, max: 2, asked: Vec::new() };
    damage_level(&mut w);
    assert_eq!(w.asked, ["current", "max"]);
}

struct Dead {
    creature: bool,
    flag: u32,
    hp: i16,
}

impl DeadWorld for Dead {
    fn is_creature(&mut self) -> bool {
        self.creature
    }
    fn creature_10e8(&mut self) -> u32 {
        self.flag
    }
    fn creature_current_hit_points(&mut self) -> i16 {
        self.hp
    }
    fn current_hit_points(&mut self) -> i16 {
        self.hp
    }
}

#[test]
fn dead_at_its_hit_points() {
    assert!(!get_dead(&mut Dead { creature: true, flag: 1, hp: -9 }));
    assert!(get_dead(&mut Dead { creature: true, flag: 1, hp: -10 }));
    assert!(get_dead(&mut Dead { creature: true, flag: 0, hp: 0 }));
    assert!(!get_dead(&mut Dead { creature: false, flag: 1, hp: 1 }));
    assert!(get_dead(&mut Dead { creature: false, flag: 0, hp: 0 }));
}

#[test]
fn damage_immunities() {
    let (mut o, _) = made(INVALID, false);
    o.set_damage_immunity(0b1100, 120);
    assert_eq!(o.immunities.unwrap()[2], 100, "the lowest bit, clamped");
    o.set_damage_immunity(0x8000, 50);
    assert_eq!(o.immunities.unwrap(), { let mut b = [0i8; 15]; b[2] = 100; b }, "bit 15 is past the 15");
    o.immunities.as_mut().unwrap()[4] = -128;
    assert_eq!((o.damage_immunity(2), o.damage_immunity(4)), (100, -100));
    // By flags: the lowest, but a 0 so far is replaced by the next bit's answer.
    let table = |v: [i8; 4]| move |b: u8| v[b as usize];
    assert_eq!(damage_immunity_by_flags(0b11, table([0, 50, 0, 0])), 50);
    assert_eq!(damage_immunity_by_flags(0b11, table([50, 0, 0, 0])), 0);
    assert_eq!(damage_immunity_by_flags(0b111, table([30, -20, 10, 0])), -20);
    let mut calls = Vec::new();
    damage_immunity_by_flags(0b111, |b| {
        calls.push(b);
        [30i8, -20, 10][b as usize]
    });
    assert_eq!(calls, [0, 1, 1, 2], "asked again when lower");
    // : an exact bit only.
    o.last_damage.as_mut().unwrap()[3] = 77;
    assert_eq!((o.last_damage(8), o.last_damage(9), o.last_damage(0x8000)), (77, 0, 0));
}

#[test]
fn looping_visuals() {
    let (mut o, _) = made(INVALID, false);
    o.add_looping_visual(5, 1, 0);
    o.add_looping_visual(6, 2, 1);
    o.add_looping_visual(5, 3, 0);
    o.remove_looping_visual(5);
    assert_eq!(o.looping_visuals.items.iter().map(|v| v.target).collect::<Vec<_>>(), [1, 2], "the last one with the visual goes");
    assert_eq!(o.looping_visuals.capacity, 16);
}

/// Effects by handle: (type, subtype, creator).
struct Fx(std::collections::HashMap<u32, (u16, u16, u32)>, Vec<u32>);

impl EffectView for Fx {
    fn kind(&self, e: u32) -> u16 {
        self.0[&e].0
    }
    fn subtype(&self, e: u32) -> u16 {
        self.0[&e].1
    }
    fn creator(&self, e: u32) -> u32 {
        self.0[&e].2
    }
    fn remove(&mut self, effects: &mut ExoArray<u32>, e: u32) {
        self.1.push(e);
        effects.remove(&e);
    }
}

#[test]
fn the_effect_list_helpers() {
    let (mut o, _) = made(INVALID, false);
    let mut fx = Fx([(1, (10, 1, 7)), (2, (10, 1, 7)), (3, (10, 1, 8)), (4, (9, 1, 9)), (5, (10, 3, 9)), (6, (10, 1, 0))].into_iter().collect(), Vec::new());
    for e in [1, 2, 3] {
        o.effects.add(e);
    }
    o.remove_effects_by(&mut fx, 7);
    assert_eq!((fx.1.as_slice(), o.effects.items.as_slice()), (&[1][..], &[2, 3][..]), "the effect moved into the place is skipped");
    o.effects.items.clear();
    for e in [1, 4, 5, 6, 3] {
        o.effects.add(e);
    }
    fx.1.clear();
    o.commandable = 0;
    o.id = 8;
    o.remove_effects_but_own(&mut fx, 1);
    // From the last: 3 is its own (kept), 6 goes (restart), 5 is equipped, 4 is type 9, 1 goes.
    assert_eq!(fx.1, [6, 1]);
    assert_eq!((o.effects.items.as_slice(), o.commandable), (&[4, 5, 3][..], 1));
    o.effects_on.add(0x44);
    forget_effects_on(&mut o, 0x44, Some(&[8]));
    assert_eq!(o.effects_on.len(), 1, "the target still holds one of this object's effects");
    forget_effects_on(&mut o, 0x44, None);
    assert_eq!(o.effects_on.len(), 1);
    forget_effects_on(&mut o, 0x44, Some(&[3]));
    assert!(o.effects_on.is_empty());
}

#[derive(Default)]
struct Hostiles {
    objects: std::collections::HashMap<u32, (u8, u32)>,
    creatures: std::collections::HashMap<u32, Hostile>,
    aoe_creator: Option<Hostile>,
    dead: u32,
    hp: i16,
    self_creature: bool,
    self_area: bool,
    self_78: u32,
}

impl HostileWorld for Hostiles {
    fn object(&mut self, id: u32) -> Option<(u8, u32)> {
        self.objects.get(&id).copied()
    }
    fn area_of_effect_creator(&mut self, _: u32) -> Option<Hostile> {
        self.aoe_creator
    }
    fn creature(&mut self, id: u32) -> Option<Hostile> {
        self.creatures.get(&id).copied()
    }
    fn dead(&mut self, _: &Hostile) -> u32 {
        self.dead
    }
    fn current_hit_points(&mut self, _: &Hostile) -> i16 {
        self.hp
    }
    fn self_is_creature(&mut self) -> bool {
        self.self_creature
    }
    fn self_has_area(&mut self) -> bool {
        self.self_area
    }
    fn self_stats_78(&mut self) -> u32 {
        self.self_78
    }
}

#[test]
fn the_last_hostile_actor() {
    let (mut o, _) = made(0x10, false);
    let mut w = Hostiles::default();
    set_last_hostile_actor(&mut o, &mut w, 0x99, 1);
    assert_eq!(o.last_hostile, 0x99, "direct");
    set_last_hostile_actor(&mut o, &mut w, 0x20, 0);
    assert_eq!(o.last_hostile, 0x99, "no such object: as it was");
    let foe = Hostile { id: 0x20, party_member: 0, stats_78: 4 };
    w.objects.insert(0x20, (kind::CREATURE, 0x20));
    w.creatures.insert(0x20, foe);
    w.hp = 5;
    set_last_hostile_actor(&mut o, &mut w, 0x20, 0);
    assert_eq!(o.last_hostile, 0x20);
    // Itself is no hostile actor.
    w.objects.insert(0x10, (kind::CREATURE, 0x10));
    set_last_hostile_actor(&mut o, &mut w, 0x10, 0);
    assert_eq!(o.last_hostile, INVALID);
    // A creature in an area with the same stats leaves it as it is.
    o.last_hostile = 0x77;
    w.self_creature = true;
    w.self_area = true;
    w.self_78 = 4;
    set_last_hostile_actor(&mut o, &mut w, 0x20, 0);
    assert_eq!(o.last_hostile, 0x77);
    w.self_78 = 5;
    // A party member at 0 hit points is forgotten; a dead one too.
    w.creatures.insert(0x20, Hostile { party_member: 1, ..foe });
    w.hp = 0;
    set_last_hostile_actor(&mut o, &mut w, 0x20, 0);
    assert_eq!(o.last_hostile, INVALID);
    w.hp = 3;
    set_last_hostile_actor(&mut o, &mut w, 0x20, 0);
    assert_eq!(o.last_hostile, 0x20);
    w.dead = 1;
    set_last_hostile_actor(&mut o, &mut w, 0x20, 0);
    assert_eq!(o.last_hostile, INVALID);
    // An area of effect stands for its creator.
    w.dead = 0;
    w.objects.insert(0x30, (kind::AREA_OF_EFFECT, 0x30));
    w.aoe_creator = Some(Hostile { id: 0x31, party_member: 0, stats_78: 9 });
    set_last_hostile_actor(&mut o, &mut w, 0x30, 0);
    assert_eq!(o.last_hostile, 0x31);
    // A placeable actor: forgotten. A plot object forgets whatever the actor.
    w.objects.insert(0x40, (kind::PLACEABLE, 0x40));
    set_last_hostile_actor(&mut o, &mut w, 0x40, 0);
    assert_eq!(o.last_hostile, INVALID);
    o.plot = 1;
    o.last_hostile = 5;
    set_last_hostile_actor(&mut o, &mut w, 0x20, 0);
    assert_eq!(o.last_hostile, INVALID);
}

struct Portraits(Vec<[u8; 16]>);

impl PortraitWorld for Portraits {
    fn base_resref(&mut self, row: u16) -> Vec<u8> {
        if row == 3 { b"Kreia".to_vec() } else { Vec::new() }
    }
    fn set_portrait(&mut self, resref: [u8; 16]) {
        self.0.push(resref);
    }
}

#[test]
fn portraits() {
    let (mut o, _) = made(INVALID, false);
    let mut w = Portraits(Vec::new());
    set_portrait_id(&mut o, &mut w, 3);
    set_portrait_id(&mut o, &mut w, 9);
    set_portrait_id(&mut o, &mut w, 0xfffe);
    let mut kreia = [0u8; 16];
    kreia[..8].copy_from_slice(b"po_kreia");
    let mut po = [0u8; 16];
    po[..3].copy_from_slice(b"po_");
    assert_eq!(w.0, [kreia, po, [0; 16]]);
    assert_eq!(o.get_portrait_id(), 0xfffe);
    o.set_portrait(*b"PO_ATTON\0\0\0\0\0\0\0\0");
    assert_eq!(&o.get_portrait()[..8], b"po_atton");
}

struct Players {
    debug: bool,
    sent: Vec<(u32, OverflowMessage)>,
}

impl OverflowWorld for Players {
    fn debug_mode(&mut self) -> bool {
        self.debug
    }
    fn player_creatures(&mut self) -> Option<Vec<u32>> {
        Some(vec![0x7fff_ffff])
    }
    fn ai_master(&mut self) -> (Vec<u8>, u32, [u32; 5]) {
        (b"busy".to_vec(), 4, [1, 0, 1, 1, 0])
    }
    fn send(&mut self, c: u32, m: OverflowMessage) {
        self.sent.push((c, m));
    }
}

#[test]
fn report_overflow_only_in_debug_mode() {
    let (mut o, _) = made(0x12, false);
    o.tag = b"door01".to_vec();
    let mut w = Players { debug: false, sent: Vec::new() };
    report_overflow(&o, &mut w, 0xa1, 76, 0);
    assert!(w.sent.is_empty());
    w.debug = true;
    report_overflow(&o, &mut w, 0xa3, 1, 2);
    let (c, m) = &w.sent[0];
    assert_eq!(*c, 0x7fff_ffff);
    assert_eq!(*m, OverflowMessage { code: 0xa3, ints: vec![1, 2, 4, 0b1101], objects: [INVALID, 0x12], strings: vec![b"door01".to_vec(), b"busy".to_vec()] });
    // The 0xa3 test is on the whole dword; the message number is its word.
    report_overflow(&o, &mut w, 0x1_00a3, 1, 2);
    assert_eq!(w.sent[1].1, OverflowMessage { code: 0xa3, ints: vec![1, 2], objects: [INVALID, 0x12], strings: vec![b"door01".to_vec()] });
}

#[test]
fn the_destructor_s_order() {
    let (mut o, _) = made(0x12, false);
    o.owned = 0x500;
    o.patterns.add(0x600);
    o.effects.add(0x701);
    o.effects.add(0x702);
    o.client = 0x900;
    let mut node: ActionNode<u32> = ActionNode::new(0x25, 0, 1);
    crate::actions::add_action_node_parameter(&mut node, 0, param::SITUATION, Value::Situation(0x800));
    o.actions.push_back(node);
    let t = o.destroy(true);
    use Teardown::*;
    assert_eq!(
        t,
        [DeleteOwned(0x500), DestroyPattern(0x600), ClearMatchedExpressionStrings, DeleteFromTable(0x12), DestroyEffect(0x702), DestroyEffect(0x701), DeleteSituation(0x800), DetachClient(0x900)]
    );
    assert!(o.actions.is_empty() && o.effects.is_empty() && o.client == 0 && o.vtable == GAME_OBJECT_VTABLE);
}

#[test]
fn small_virtuals_and_tables() {
    assert_eq!((animation_stationary(0x2712), animation_stationary(0x2710), animation_stationary(0x2795)), (0, 1, 0));
    assert_eq!((walk_animation(0x276d), walk_animation(0x2713)), (1, 0));
    assert_eq!((virtuals::dialog_resref(), virtuals::lock_orientation_to_object(), virtuals::gender()), ([0; 16], INVALID, 0));
    let (mut o, _) = made(INVALID, false);
    o.stamp_time(5_000_123_456);
    assert_eq!((o.f68, o.f70), (5_000_123, 0));
    o.set_area(Some(0x33));
    assert_eq!(o.area, 0x33);
    o.set_area(None);
    assert_eq!(o.area, INVALID);
}

struct Client(Option<u32>, Vec<u32>);

impl ClientWorld for Client {
    fn client_of(&mut self, _: u32) -> Option<u32> {
        self.0
    }
    fn attach(&mut self, c: u32) {
        self.1.push(c);
    }
}

struct Record(bool);

impl FadeWorld for Record {
    fn player_record(&mut self, _: u32, _: Fade, _: u32) -> bool {
        self.0
    }
}

#[test]
fn the_client_object_and_the_fades() {
    let (mut o, _) = made(INVALID, false);
    let mut w = Client(Some(0x4000), Vec::new());
    assert_eq!(o.get_client_object(&mut w), 0x4000);
    assert_eq!(o.get_client_object(&mut Client(Some(0x5000), Vec::new())), 0x4000, "kept once set");
    assert_eq!(w.1, [0x4000]);
    o.detach_client();
    assert_eq!(o.get_client_object(&mut Client(Some(0), Vec::new())), 0, "a virtual answering 0 attaches nothing");
    o.set_fade(&mut Record(true), Fade::Out, 9);
    assert_eq!(o.fade_out, 0, "the player's record took it");
    o.set_fade(&mut Record(false), Fade::Out, 9);
    o.set_fade(&mut Record(false), Fade::F230, 7);
    o.set_fade(&mut Record(false), Fade::F234, 5);
    assert_eq!((o.fade_out, o.f230, o.f234), (9, 7, 5));
}
