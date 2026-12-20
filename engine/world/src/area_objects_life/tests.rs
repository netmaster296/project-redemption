use super::*;
use crate::gff::File;
use crate::loc::NoTalk;
use crate::rules::{NoRules, TableSet};
use tsl_formats::gff::{Field, Gff, Struct, Value};

const AREA: ObjectId = ObjectId(0x40);
const OTHER_AREA: ObjectId = ObjectId(0x41);

fn field(label: &str, value: Value) -> Field {
    Field { label: label.to_string(), value }
}

fn gff(kind: &str, fields: Vec<Field>) -> Vec<u8> {
    Gff { file_type: kind.to_string(), root: Struct { id: u32::MAX, fields } }.write()
}

fn name(text: &str) -> [u8; 16] {
    crate::object::resref_of_text(text.as_bytes())
}

/// Templates by name and type.
struct Templates(Vec<(&'static str, u16, Vec<u8>)>);

impl Resources for Templates {
    fn with_gff(&self, resref: &[u8; 16], restype: u16, f: &mut dyn FnMut(&dyn Reader)) -> bool {
        let Some((_, _, bytes)) = self.0.iter().find(|(n, t, _)| name(n) == *resref && *t == restype) else { return false };
        let Some(file) = File::new(bytes) else { return false };
        f(&file);
        true
    }
}

#[derive(Default)]
struct Client {
    there: bool,
    calls: Vec<(&'static str, u32)>,
}

impl ClientSound for Client {
    fn client_sound(&mut self) -> bool {
        self.calls.push(("lookup", 0));
        self.there
    }
    fn client_fade_and_stop(&mut self, argument: u32) {
        self.calls.push(("fade", argument));
    }
    fn client_volume(&mut self, volume: u32) {
        self.calls.push(("volume", volume));
    }
    fn client_pitch_variance(&mut self, value: u32) {
        self.calls.push(("pitch", value));
    }
    fn client_fixed_variance(&mut self, value: u32) {
        self.calls.push(("fixed", value));
    }
}

#[derive(Default)]
struct Server {
    message: bool,
    list: Option<Vec<Player>>,
    sent: Vec<(u32, Vec<u8>)>,
}

impl Players for Server {
    fn sws_message(&mut self) -> bool {
        self.message
    }
    fn player_list(&mut self) -> Option<Vec<Player>> {
        self.list.clone()
    }
    fn send(&mut self, player: u32, frame: Vec<u8>) {
        self.sent.push((player, frame));
    }
}

fn players() -> Vec<Player> {
    vec![
        Player { id: 1, creature: true, area: Some(AREA) },
        Player { id: 2, creature: false, area: None },
        Player { id: 3, creature: true, area: Some(OTHER_AREA) },
    ]
}

const SNAN: u32 = 0x7f80_0001;

#[test]
fn x87_quiets_a_signaling_nan_only() {
    assert_eq!(x87(SNAN), 0x7fc0_0001);
    assert_eq!(x87(0xff80_0001), 0xffc0_0001);
    for b in [0, 0x8000_0000, 1.5f32.to_bits(), 0x7f80_0000, 0x7fc0_0000, 0x0000_0001] {
        assert_eq!(x87(b), b);
    }
}

#[test]
fn the_scalar_deleting_destructors_free_the_object_on_bit_0() {
    for (flags, freed) in [(0, false), (1, true), (2, false), (3, true)] {
        let mut r = Record::default();
        destroy_with_flags(&mut r, flags, |l| l.ai_remove());
        let mut want = vec![Call::AiRemove];
        if freed {
            want.push(Call::Free(Freed::Object));
        }
        assert_eq!(r.calls, want, "flags {flags}");
    }
}

// --- the sound object -------------------------------------------------------------------------

#[test]
fn the_sound_object_joins_an_area_through_its_removal() {
    // In an area already: asks GetArea twice, removes, clears; then the new one.
    let mut o = Object::new(ObjectId(7));
    o.area = OTHER_AREA;
    let mut r = Record { area: Some(OTHER_AREA), ..Record::default() };
    assert_eq!(sound_add_to_area(&mut o, &mut r, Some(AREA), 1), Ok(()));
    assert_eq!(
        r.calls,
        [Call::Area, Call::Area, Call::AreaRemoves(OTHER_AREA), Call::SetArea(None), Call::SetArea(Some(AREA)), Call::AreaAdds(AREA, 1), Call::Module, Call::ModuleFilesTag]
    );
    assert_eq!(o.area, AREA);
    // No area given: only the removal (SetArea(NULL) writes OBJECT_INVALID).
    let mut r = Record::default();
    assert_eq!(sound_add_to_area(&mut o, &mut r, None, 0), Ok(()));
    assert_eq!(r.calls, [Call::Area, Call::SetArea(None)]);
    assert_eq!(o.area, INVALID);
    // No module: the engine calls on NULL.
    let mut r = Record { module: false, ..Record::default() };
    assert!(sound_add_to_area(&mut o, &mut r, Some(AREA), 0).is_err());
}

#[test]
fn the_sound_setters_follow_expected() {
    let mut s = Sound::new(ObjectId(7));
    // Volume: clamped to 0x7f first, then a negative one to 0; an unchanged value calls nothing
    // (the constructor's is 0x7f).
    let mut c = Client { there: true, ..Client::default() };
    sound_set_volume(&mut s, &mut c, 0x7f);
    assert!(c.calls.is_empty());
    s.volume = 10;
    sound_set_volume(&mut s, &mut c, 200);
    assert_eq!((s.volume, &c.calls[..]), (0x7f, &[("lookup", 0), ("volume", 0x7f)][..]));
    let mut c = Client { there: true, ..Client::default() };
    sound_set_volume(&mut s, &mut c, 0x7f);
    assert!(c.calls.is_empty(), "unchanged");
    sound_set_volume(&mut s, &mut c, -5);
    assert_eq!((s.volume, c.calls.last()), (0, Some(&("volume", 0))));
    // Without the client's sound object the field still changes.
    let mut c = Client::default();
    sound_set_volume(&mut s, &mut c, 64);
    assert_eq!((s.volume, &c.calls[..]), (64, &[("lookup", 0)][..]));
    // Pitch variance: 0.0 against -0.0 is equal (fucompp), a NaN always differs.
    s.pitch_variation = 0;
    let mut c = Client { there: true, ..Client::default() };
    sound_set_pitch_variance(&mut s, &mut c, 0x8000_0000);
    assert!(c.calls.is_empty());
    sound_set_pitch_variance(&mut s, &mut c, SNAN);
    assert_eq!((s.pitch_variation, c.calls.last()), (0x7fc0_0001, Some(&("pitch", 0x7fc0_0001))));
    let n = c.calls.len();
    sound_set_pitch_variance(&mut s, &mut c, 0x7fc0_0001);
    assert_eq!(c.calls.len(), n + 2, "NaN against NaN is a change");
    // The fixed variance is the same on.
    let mut c = Client { there: true, ..Client::default() };
    sound_set_fixed_variance(&mut s, &mut c, 1.0f32.to_bits());
    assert!(c.calls.is_empty(), "the constructor's 1.0");
    sound_set_fixed_variance(&mut s, &mut c, 0.5f32.to_bits());
    assert_eq!((s.fixed_variance, c.calls.last()), (0.5f32.to_bits(), Some(&("fixed", 0.5f32.to_bits()))));
    // Fade and stop: Active 0, the argument handed on.
    s.active = 1;
    let mut c = Client { there: true, ..Client::default() };
    sound_fade_and_stop(&mut s, &mut c, 3);
    assert_eq!((s.active, &c.calls[..]), (0, &[("lookup", 0), ("fade", 3)][..]));
}

#[test]
fn the_sound_broadcasts_reach_every_player_whose_object_is_a_creature() {
    let mut s = Sound::new(ObjectId(0x77));
    s.active = 0;
    let mut p = Server { message: true, list: Some(players()), ..Server::default() };
    sound_play(&mut s, &mut p);
    assert_eq!(s.active, 1);
    let frame = |a: u32, args: &[u32]| tsl_net::rest::plain(tsl_net::rest::find(a).unwrap(), args, &[]);
    assert_eq!(p.sent, [(1, frame(0x0063_aec0, &[1, 0x77])), (3, frame(0x0063_aec0, &[3, 0x77]))]);
    sound_stop(&mut s, &mut p);
    assert_eq!((s.active, p.sent.len(), &p.sent[2].1), (0, 4, &frame(0x0063_af30, &[1, 0x77])));
    // Without the message object, or the list, nothing is sent (the field is still written).
    for server in [Server { message: false, list: Some(players()), ..Server::default() }, Server { message: true, list: None, ..Server::default() }] {
        let mut p = server;
        sound_play(&mut s, &mut p);
        assert!(p.sent.is_empty());
        assert_eq!(s.active, 1);
    }
}

#[test]
fn the_sound_position_is_set_and_sent_only_when_it_changes() {
    let mut s = Sound::new(ObjectId(0x77));
    s.object.position = [1.0f32.to_bits(), 2.0f32.to_bits(), 0];
    let mut r = Record::default();
    let mut p = Server { message: true, list: Some(players()), ..Server::default() };
    // The same place, -0.0 for 0.0: Vector operator== says equal.
    sound_set_position(&mut s, &mut r, &mut p, [1.0f32.to_bits(), 2.0f32.to_bits(), 0x8000_0000]);
    assert!(r.calls.is_empty() && p.sent.is_empty());
    let to = [3.0f32.to_bits(), 2.0f32.to_bits(), 0];
    sound_set_position(&mut s, &mut r, &mut p, to);
    assert_eq!(r.calls, [Call::SetPosition(to, 1, 1, 0)]);
    assert_eq!(s.object.position, to);
    let frame = tsl_net::rest::plain(tsl_net::rest::find(0x0063_afa0).unwrap(), &[1, 0x77, to[0], to[1], to[2]], &[]);
    assert_eq!(p.sent.first(), Some(&(1, frame)));
    assert_eq!(p.sent.len(), 2);
}

#[test]
fn the_sound_template_answers_load_or_nothing() {
    let uts = gff("UTS ", vec![field("Tag", Value::String("Wind".into())), field("Sounds", Value::List(vec![Struct { id: 0, fields: vec![field("Sound", Value::ResRef(tsl_formats::ResRef::new("as_wind")))] }]))]);
    let res = Templates(vec![("wind", restype::UTS, uts)]);
    let mut s = Sound::new(ObjectId(1));
    assert_eq!(sound_load_from_template(&mut s, &res, &name("wind")), 1);
    assert_eq!((s.object.tag.as_slice(), s.sounds.len()), (&b"wind"[..], 1));
    // Missing: 0. A UTS without Sounds: Load's own answer (ZPosition's found flag, 0).
    assert_eq!(sound_load_from_template(&mut Sound::new(ObjectId(2)), &res, &name("nothing")), 0);
    let res = Templates(vec![("bare", restype::UTS, gff("UTS ", vec![]))]);
    assert_eq!(sound_load_from_template(&mut Sound::new(ObjectId(3)), &res, &name("bare")), 0);
    // Another type of the same name isn't a UTS.
    let res = Templates(vec![("wind", restype::UTM, gff("UTM ", vec![]))]);
    assert_eq!(sound_load_from_template(&mut Sound::new(ObjectId(4)), &res, &name("wind")), 0);
}

#[test]
fn the_sound_destructor_frees_its_list() {
    let mut s = Sound::new(ObjectId(1));
    s.sounds.push(name("a"));
    let mut r = Record::default();
    sound_destroy(&mut s, &mut r);
    assert_eq!(r.calls, [Call::Free(Freed::Sounds)]);
    assert!(s.sounds.is_empty());
    sound_event_handler(&mut s, 1, 2, 3, (4, 5));
}

// --- the store -------------------------------------------------------------------------------

#[test]
fn the_store_constructor_and_destructor() {
    let mut r = Record::default();
    let mut s = construct_store(&mut r, ObjectId(9));
    assert_eq!(r.calls, [Call::AiAdd]);
    assert_eq!((s.buy_sell_flag, s.bonus_mark_down, s.bonus_mark_up, s.object.id), (3, 0, 0, ObjectId(9)));
    // In an area: GetArea's answer only leads to the empty void_return.
    let mut r = Record { area: Some(AREA), ..Record::default() };
    store_destroy(&mut s, &mut r);
    assert_eq!(r.calls, [Call::Free(Freed::StoreRepository), Call::Area, Call::AiRemove, Call::Module, Call::ModuleUnfilesTag]);
    let mut r = Record { module: false, ..Record::default() };
    store_destroy(&mut s, &mut r);
    assert_eq!(r.calls, [Call::Free(Freed::StoreRepository), Call::Area, Call::AiRemove, Call::Module]);
}

#[test]
fn the_store_joins_an_area_without_leaving_the_old_one() {
    let mut s = Store::new(ObjectId(9));
    s.object.area = OTHER_AREA;
    let mut r = Record { area: Some(OTHER_AREA), ..Record::default() };
    let at = [SNAN, 2.0f32.to_bits(), 3.0f32.to_bits()];
    assert_eq!(store_add_to_area(&mut s, &mut r, Some(AREA), at, 1), Ok(()));
    let quiet = [0x7fc0_0001, 2.0f32.to_bits(), 3.0f32.to_bits()];
    assert_eq!(r.calls, [Call::SetArea(Some(AREA)), Call::SetPosition(quiet, 0, 1, 0), Call::Area, Call::AreaAdds(AREA, 1)]);
    assert_eq!((s.object.area, s.object.position), (AREA, quiet));
    let mut r = Record::default();
    assert_eq!(store_add_to_area(&mut s, &mut r, None, at, 1), Ok(()));
    assert!(r.calls.is_empty(), "no area: nothing (not even a removal)");
}

#[test]
fn the_store_template() {
    let utm = gff("UTM ", vec![field("Tag", Value::String("Merchant".into())), field("MarkUp", Value::Int(30))]);
    let res = Templates(vec![("merchant", restype::UTM, utm)]);
    let mut s = Store::new(ObjectId(2));
    let mut tops = Vec::new();
    assert_eq!(store_load_from_template(&res, &name("merchant"), &mut |r, top| {
        tops.push(top);
        s.load(r, top, &NoTalk);
    }), 1);
    assert_eq!((s.mark_up, tops.len()), (30, 1));
    let mut called = false;
    assert_eq!(store_load_from_template(&res, &name("other"), &mut |_, _| called = true), 0);
    assert!(!called);
}

// --- the area of effect ------------------------------------------------------------------------

fn aoe() -> AreaOfEffect {
    AreaOfEffect::constructed(ObjectId(0x50), (0, 0))
}

#[test]
fn the_effect_spell_id_is_0x274() {
    let mut a = aoe();
    assert_eq!(aoe_effect_spell_id(&a), u32::MAX);
    aoe_set_effect_spell_id(&mut a, 12);
    assert_eq!((aoe_effect_spell_id(&a), a.spell_id), (12, 12));
}

#[test]
fn the_area_of_effect_leaves_and_joins_an_area() {
    let mut a = aoe();
    let mut r = Record { area: Some(AREA), ..Record::default() };
    aoe_remove_from_area(&mut a, &mut r);
    assert_eq!(
        r.calls,
        [Call::Area, Call::RemoveFromSubAreas(1), Call::Area, Call::AreaRemoves(AREA), Call::Area, Call::SubareasRemove(AREA), Call::SetArea(None), Call::SetPosition([0; 3], 1, 1, 0), Call::Visible(0)]
    );
    // A circle: no corners, the area's lists, visible, UpdateSubAreas.
    let mut r = Record::default();
    let at = [1.0f32.to_bits(); 3];
    assert_eq!(aoe_add_to_area(&mut a, &mut r, Some(AREA), at, 0), Ok(()));
    assert_eq!(
        r.calls,
        [Call::SetArea(Some(AREA)), Call::SetPosition(at, 0, 1, 0), Call::Area, Call::AreaAdds(AREA, 0), Call::Area, Call::SubareasAppend(AREA), Call::Visible(1), Call::UpdateSubAreas(0)]
    );
    let mut r = Record::default();
    assert_eq!(aoe_add_to_area(&mut a, &mut r, None, at, 0), Ok(()));
    assert!(r.calls.is_empty());
}

#[test]
fn a_rectangles_corners_are_made_then_getposition_never_returns() {
    let mut a = aoe();
    a.set_shape(1, 4.0f32.to_bits(), 6.0f32.to_bits());
    a.object.orientation = [0, 2.0f32.to_bits(), 0];
    let mut r = Record::default();
    assert!(aoe_add_to_area(&mut a, &mut r, Some(AREA), [0; 3], 0).is_err());
    // d = (0, 1, 0), p = (-1, 0, 0): the corners before the halving.
    let c = a.corners.unwrap().map(|v| v.map(f32::from_bits));
    assert_eq!(c, [[-4.0, 6.0, 0.0], [4.0, 6.0, 0.0], [4.0, -6.0, 0.0], [-4.0, -6.0, 0.0]]);
    assert_eq!(r.calls.last(), Some(&Call::AoePosition));
    // Were GetPosition to answer (it can't for a rectangle), each corner is halved and moved there.
    let mut a2 = aoe();
    a2.set_shape(1, 4.0f32.to_bits(), 6.0f32.to_bits());
    a2.object.orientation = [0, 1.0f32.to_bits(), 0];
    let mut r = Record { aoe_position: Some([10.0f32.to_bits(), 20.0f32.to_bits(), 0]), ..Record::default() };
    assert_eq!(aoe_add_to_area(&mut a2, &mut r, Some(AREA), [0; 3], 0), Ok(()));
    assert_eq!(a2.corners.unwrap()[1].map(f32::from_bits), [12.0, 23.0, 0.0]);
}

#[test]
fn the_link_moves_between_creatures_lists() {
    let mut a = aoe();
    let mut r = Record { objects: vec![(5, Linked::Creature), (6, Linked::Creature), (8, Linked::Other)], ..Record::default() };
    // From none: no removal lookup, the new one appended.
    assert_eq!(aoe_set_linked(&mut a, &mut r, 5), Ok(()));
    assert_eq!(r.calls, [Call::Linked(5), Call::LinkedListAppend(5)]);
    r.calls.clear();
    assert_eq!(aoe_set_linked(&mut a, &mut r, 6), Ok(()));
    assert_eq!(r.calls, [Call::Linked(5), Call::LinkedListRemove(5), Call::Linked(6), Call::LinkedListAppend(6)]);
    // A missing object: the id is still stored.
    r.calls.clear();
    assert_eq!(aoe_set_linked(&mut a, &mut r, 7), Ok(()));
    assert_eq!((a.linked_to_object, &r.calls[..]), (7, &[Call::Linked(6), Call::LinkedListRemove(6), Call::Linked(7)][..]));
    // An object that isn't a creature: the game's list call on NULL.
    assert!(aoe_set_linked(&mut a, &mut r, 8).is_err());
}

#[test]
fn the_area_of_effect_destructor() {
    let mut a = aoe();
    a.set_shape(1, 1.0f32.to_bits(), 1.0f32.to_bits());
    a.linked_to_object = 5;
    let mut r = Record { objects: vec![(5, Linked::Creature)], ..Record::default() };
    assert_eq!(aoe_destroy(&mut a, &mut r), Ok(()));
    assert_eq!(
        r.calls,
        [
            Call::Linked(5),
            Call::LinkedListRemove(5),
            Call::Area,
            Call::SetArea(None),
            Call::SetPosition([0; 3], 1, 1, 0),
            Call::Visible(0),
            Call::Free(Freed::Corners),
            Call::AiRemove,
            Call::Module,
            Call::ModuleUnfilesTag
        ]
    );
    assert!(a.corners.is_none());
    // OBJECT_INVALID isn't looked up; no corners, nothing freed.
    let mut b = aoe();
    let mut r = Record::default();
    assert_eq!(aoe_destroy(&mut b, &mut r), Ok(()));
    assert_eq!(r.calls[0], Call::Area);
    assert!(!r.calls.contains(&Call::Free(Freed::Corners)));
}

#[test]
fn the_area_of_effect_follows_its_creatures_jump_within_its_area() {
    let mut a = aoe();
    a.linked_to_object = 5;
    let at = [2.0f32.to_bits(); 3];
    let mut r = Record { area: Some(AREA), creatures: vec![(5, Some(AREA))], ..Record::default() };
    aoe_follow_jump(&mut a, &mut r, Some(AREA), at);
    assert_eq!(
        r.calls,
        [
            Call::CreatureArea(5),
            Call::Area,
            Call::CreatureSubareasRemove(5),
            Call::RemoveFromSubAreas(0),
            Call::SetPosition(at, 1, 1, 0),
            Call::CreatureSubareasAddUnique(5),
            Call::UpdateSubAreas(0)
        ]
    );
    // Another area, or no creature: nothing after the lookups.
    let mut r = Record { area: Some(AREA), creatures: vec![(5, Some(AREA))], ..Record::default() };
    aoe_follow_jump(&mut a, &mut r, Some(OTHER_AREA), at);
    assert_eq!(r.calls, [Call::CreatureArea(5), Call::Area]);
    let mut r = Record { area: Some(AREA), ..Record::default() };
    aoe_follow_jump(&mut a, &mut r, Some(AREA), at);
    assert_eq!(r.calls, [Call::CreatureArea(5)]);
}

// --- the encounter -----------------------------------------------------------------------------

#[test]
fn the_encounter_constructor_calls_in_order() {
    let mut r = Record { now: (3, 4000), ..Record::default() };
    let (e, now) = construct_encounter(&mut r, ObjectId(0x30), &NoRules);
    let mut want = vec![Call::AiAdd, Call::WorldTime];
    want.extend((0..0x33).map(Call::PowersAppend));
    want.push(Call::SpawnIfAppropriate(1));
    want.push(Call::SetPosition([0; 3], 1, 1, 0));
    assert_eq!(r.calls, want);
    assert_eq!(now, (3, 4000));
    assert_eq!((e.faction, e.reset_time, e.max_creatures, e.rec_creatures, e.area_list_max, e.active), (1, 0x3c, 8, 2, 0x10, 1));
    assert_eq!((e.last_entered, e.last_left, e.started, e.difficulty, e.spawn_option, e.reset), (INVALID.0, INVALID.0, 0, 0, 0, 0));
    assert_eq!(encounter_first_name(&e), &e.loc_name);
}

#[test]
fn the_difficulty_reads_encdifficulty_as_a_float_and_truncates() {
    let table = "2DA V2.0\n\n    LABEL VALUE\n0   a     2.7\n1   b     -1.5\n2   c     ****\n";
    let mut rules = TableSet::new(0);
    rules.insert(Table::EncDifficulty, crate::c2da::C2da::load(table.as_bytes()).unwrap());
    let mut e = Encounter::new(ObjectId(1), &NoRules);
    encounter_set_difficulty(&mut e, &rules, 0);
    assert_eq!(e.difficulty, 2);
    encounter_set_difficulty(&mut e, &rules, 1);
    assert_eq!(e.difficulty as i32, -1);
    encounter_set_difficulty(&mut e, &rules, 2);
    assert_eq!(e.difficulty, 0, "an empty cell is 0.0");
    // Out of range: unchanged.
    e.difficulty = 9;
    encounter_set_difficulty(&mut e, &rules, 3);
    encounter_set_difficulty(&mut e, &rules, -1);
    assert_eq!(e.difficulty, 9);
    // Without the table: ftol(0.0).
    encounter_set_difficulty(&mut e, &NoRules, 5);
    assert_eq!(e.difficulty, 0);
    assert_eq!((ftol(f64::NAN), ftol(3e9), ftol(-0.9)), (i32::MIN, i32::MIN, 0));
}

#[test]
fn the_second_sort_swaps_greater_crs_and_clears_the_marks() {
    let c = |cr: f32| EncounterCreature { resref: name(&format!("c{cr}")), cr: cr.to_bits(), single_spawn: 0, guaranteed: 0 };
    let mut list = vec![c(1.0), c(3.0), c(f32::NAN), c(2.0)];
    let mut marks = vec![[5, 6, 7], [8, 9, 10], [11, 12, 13], [14, 15, 16]];
    resort(&mut list, &mut marks);
    // The NaN never swaps: it splits the list; each side is sorted highest first.
    assert_eq!(list.iter().map(|e| f32::from_bits(e.cr)).map(|v| if v.is_nan() { -1.0 } else { v }).collect::<Vec<_>>(), [3.0, 1.0, -1.0, 2.0]);
    assert_eq!(marks, [[8, 0, 0], [5, 0, 0], [11, 12, 13], [14, 15, 16]]);
}

#[test]
fn the_entry_reader_loads_then_sorts_again() {
    let creature = |n: &str, cr: f32| Struct { id: 0, fields: vec![field("ResRef", Value::ResRef(tsl_formats::ResRef::new(n))), field("CR", Value::Float(cr))] };
    let point = |x: f32, y: f32| Struct { id: 0, fields: vec![field("X", Value::Float(x)), field("Y", Value::Float(y)), field("Z", Value::Float(0.0))] };
    let git = gff(
        "GIT ",
        vec![
            field("Tag", Value::String("Ambush".into())),
            field("OnEntered", Value::ResRef(tsl_formats::ResRef::new("k_enc_in"))),
            field("Geometry", Value::List(vec![point(0.0, 0.0), point(4.0, 0.0), point(4.0, 4.0)])),
            field("CreatureList", Value::List(vec![creature("low", 1.0), creature("high", 5.0)])),
        ],
    );
    let file = File::new(&git).unwrap();
    let mut e = Encounter::new(ObjectId(1), &NoRules);
    e.last_cr = 7;
    assert_eq!(encounter_load_entry(&mut e, &file, 0, &NoTalk, &NoRules), 1);
    assert_eq!((e.creatures[0].resref, e.creatures[1].resref, e.last_cr), (name("high"), name("low"), 0));
    assert_eq!(&e.scripts[0][..], b"k_enc_in");
    // No geometry points: fails, the answer is 0 and the scripts aren't read.
    let bad = gff("GIT ", vec![field("Geometry", Value::List(vec![])), field("OnEntered", Value::ResRef(tsl_formats::ResRef::new("x")))]);
    let mut e = Encounter::new(ObjectId(2), &NoRules);
    assert_eq!(encounter_load_entry(&mut e, &File::new(&bad).unwrap(), 0, &NoTalk, &NoRules), 0);
    assert!(e.scripts[0].is_empty());
}

#[test]
fn the_encounter_template_drops_the_position_without_the_shape_flag() {
    let ute = gff("UTE ", vec![field("Tag", Value::String("Pack".into())), field("XPosition", Value::Float(1.0)), field("OnExit", Value::ResRef(tsl_formats::ResRef::new("k_out")))]);
    let res = Templates(vec![("pack", restype::UTE, ute)]);
    let at = [9.0f32.to_bits(), 9.0f32.to_bits(), 0];
    // default_shape 0: the position given is ignored.
    let mut e = Encounter::new(ObjectId(1), &NoRules);
    assert_eq!(encounter_load_from_template(&mut e, &res, &name("pack"), 0, Some(at), &NoTalk, &NoRules), 1);
    assert_eq!((e.object.position[0], &e.scripts[1][..]), (1.0f32.to_bits(), &b"k_out"[..]));
    assert!(e.points.is_empty());
    // With the flag: the position given wins and a default 15 x 15 square is made around it.
    let mut e = Encounter::new(ObjectId(2), &NoRules);
    assert_eq!(encounter_load_from_template(&mut e, &res, &name("pack"), 1, Some(at), &NoTalk, &NoRules), 1);
    assert_eq!((e.object.position, e.points.len()), (at, 4));
    assert_eq!(encounter_load_from_template(&mut Encounter::new(ObjectId(3), &NoRules), &res, &name("none"), 0, None, &NoTalk, &NoRules), 0);
}

// --- CSWArea ------------------------------------------------------------------------------------

#[test]
fn the_area_destructor_frees_nine_blocks_in_order() {
    let mut r = Record::default();
    area_destroy(&mut r);
    assert_eq!(r.calls, AREA_BLOCKS.map(|a| Call::Free(Freed::AreaBlock(a))));
    assert_eq!(AREA_BLOCKS, [0x1c, 0x20, 0x24, 0x28, 0x18, 0x34, 0x40, 0x4c, 0x50]);
}

#[test]
fn the_area_setters_answer_1() {
    let mut fog = Fog::default();
    assert_eq!(area_set_fog(&mut fog, SNAN, 2.0f32.to_bits(), 1, 2, 3), 1);
    assert_eq!(fog, Fog { words: [1, 2, 3], near: 0x7fc0_0001, far: 2.0f32.to_bits() });
    let mut a = Area::new(AREA);
    assert_eq!(area_set_is_night(&mut a, 5), 1);
    assert_eq!(area_set_wind(&mut a, 0xfe), 1);
    assert_eq!((a.is_night, a.wind_power), (5, 0xfe));
}

#[test]
fn static_boxes_grow_by_doubling_from_8_and_close_up_on_removal() {
    let mut s = StaticBoxes::default();
    let v = |f: f32| [f.to_bits(); 3];
    for i in 0..9 {
        assert_eq!(add_static_bounding_box(&mut s, 100 + i, v(i as f32), v(i as f32 + 1.0)), i + 1);
        assert_eq!(s.capacity, if i < 8 { 8 } else { 16 });
    }
    assert_eq!(remove_static_bounding_box(&mut s, 103), 1);
    assert_eq!((s.boxes.len(), s.capacity, s.boxes[3].id, s.boxes[3].min), (8, 16, 104, v(4.0)));
    assert_eq!(remove_static_bounding_box(&mut s, 103), 0);
    // Only the first of two with the same id goes.
    add_static_bounding_box(&mut s, 100, v(9.0), v(9.0));
    assert_eq!(remove_static_bounding_box(&mut s, 100), 1);
    assert_eq!((s.boxes[0].id, s.boxes.last().map(|b| b.id)), (101, Some(100)));
    // A capacity set past 4 (a bigger list) doubles; one below 5 that doubles below 9 is 8.
    let mut s = StaticBoxes { capacity: 4, boxes: vec![StaticBox { min: [0; 3], max: [0; 3], id: 0 }; 4] };
    add_static_bounding_box(&mut s, 1, [0; 3], [0; 3]);
    assert_eq!(s.capacity, 8);
}

// --- the rooms -----------------------------------------------------------------------------------

#[test]
fn a_room_from_its_constructor_and_layout() {
    let mut r = Room::new();
    assert_eq!((r.orientation, r.ambient_scale, r.env_audio, r.placeholder), ([1.0f32.to_bits(), 0, 0, 0], 1.0f32.to_bits(), 0, 0));
    r.set_room_info(name("****"), [1, 2, 3]);
    assert_eq!((r.placeholder, r.position), (1, [1, 2, 3]));
    r.set_room_info(name("203tel_01a"), [4, 5, 6]);
    assert_eq!((r.placeholder, &r.model[..10]), (0, &b"203tel_01a"[..]));
    // The first name equal ignoring case; none leaves the constructor's values.
    let names = vec![b"other".to_vec(), b"203TEL_01A".to_vec(), b"203tel_01a".to_vec()];
    r.set_room_env_audio_props(&names, &[7, 8, 9], &[0.5f32.to_bits(), SNAN, 2.0f32.to_bits()]);
    assert_eq!((r.env_audio, r.ambient_scale), (8, 0x7fc0_0001));
    let mut fresh = Room::new();
    fresh.set_room_info(name("x"), [0; 3]);
    fresh.set_room_env_audio_props(&names, &[7, 8, 9], &[0; 3]);
    assert_eq!((fresh.env_audio, fresh.ambient_scale), (0, 1.0f32.to_bits()));
    // A placeholder is never matched.
    let mut p = Room::new();
    p.set_room_info(name("****"), [0; 3]);
    p.set_room_env_audio_props(&[b"****".to_vec()], &[3], &[0]);
    assert_eq!(p.env_audio, 0);
    // Room names are CExoStrings: the text up to a NUL.
    let mut z = Room::new();
    z.set_room_info(name("abc"), [0; 3]);
    z.set_room_env_audio_props(&[b"abc\0junk".to_vec()], &[4], &[0]);
    assert_eq!(z.env_audio, 4);
}

/// SetRoomInfo's name goes through `operator=`, which lowercases all 16 bytes, and the
/// placeholder test stops at the text's NUL: what follows "****" in
/// the name is not looked at.
#[test]
fn a_rooms_name_is_lowercased_and_the_placeholder_test_stops_at_the_nul() {
    let mut raw = [0u8; 16];
    raw[..10].copy_from_slice(b"203TEL_01A");
    raw[12..].copy_from_slice(b"JUNK");
    let mut r = Room::new();
    r.set_room_info(raw, [0; 3]);
    assert_eq!(&r.model[..10], b"203tel_01a");
    assert_eq!(&r.model[12..], b"junk");
    assert_eq!(r.placeholder, 0);
    let mut dirty = [0xaau8; 16];
    dirty[..4].copy_from_slice(b"****");
    dirty[4] = 0;
    let mut p = Room::new();
    p.set_room_info(dirty, [0; 3]);
    assert_eq!(p.placeholder, 1);
    // No NUL after the four stars: not the placeholder.
    dirty[4] = b'x';
    p.set_room_info(dirty, [0; 3]);
    assert_eq!(p.placeholder, 0);
}

#[derive(Default)]
struct Meshes {
    next: u32,
    calls: Vec<String>,
    normals: Vec<[u32; 3]>,
}

impl RoomMeshes for Meshes {
    fn new_mesh(&mut self) -> u32 {
        self.next += 1;
        self.calls.push(format!("new {}", self.next));
        self.next
    }
    fn delete_mesh(&mut self, mesh: u32) {
        self.calls.push(format!("delete {mesh}"));
    }
    fn transform(&mut self, mesh: u32, position: [u32; 3]) {
        self.calls.push(format!("transform {mesh} {position:?}"));
    }
    fn stitch(&mut self, mesh: u32, other: u32, value: u32, position: [u32; 3], other_position: [u32; 3]) -> u32 {
        self.calls.push(format!("stitch {mesh} {other} {value:#x} {position:?} {other_position:?}"));
        7
    }
    fn stitch_pair(&mut self, mesh: u32, other: u32, a: u32, b: u32, position: [u32; 3], other_position: [u32; 3]) -> u32 {
        self.calls.push(format!("pair {mesh} {other} {a} {b} {position:?} {other_position:?}"));
        9
    }
    fn face_normal(&mut self, _mesh: u32, face: i32) -> Option<[u32; 3]> {
        self.normals.get(face as usize).copied()
    }
}

#[test]
fn the_server_rooms_wrappers_skip_placeholders() {
    let mut m = Meshes::default();
    let mut a = ServerRoom::new(&mut m);
    let mut b = ServerRoom::new(&mut m);
    a.room.set_room_info(name("a"), [1, 1, 1]);
    b.room.set_room_info(name("b"), [2, 2, 2]);
    a.transform(&mut m);
    assert_eq!(a.stitch(&b, SNAN, &mut m), 7);
    assert_eq!(a.stitch_pair(&b, 3, 4, &mut m), 9);
    assert_eq!(m.calls, ["new 1", "new 2", "transform 1 [1, 1, 1]", "stitch 1 2 0x7fc00001 [1, 1, 1] [2, 2, 2]", "pair 1 2 3 4 [1, 1, 1] [2, 2, 2]"]);
    b.room.set_room_info(name("****"), [0; 3]);
    m.calls.clear();
    b.transform(&mut m);
    assert_eq!((a.stitch(&b, 0, &mut m), b.stitch_pair(&a, 0, 0, &mut m)), (0, 0));
    assert!(m.calls.is_empty());
    // The face normal: (0, 0, 1) for a negative face or none.
    m.normals = vec![[1, 2, 3]];
    let up = [0, 0, 1.0f32.to_bits()];
    assert_eq!((a.face_normal(0, &mut m), a.face_normal(-1, &mut m), a.face_normal(4, &mut m)), ([1, 2, 3], up, up));
    a.destroy(&mut m);
    assert_eq!((a.mesh, m.calls.last().map(String::as_str)), (0, Some("delete 1")));
    m.calls.clear();
    a.destroy(&mut m);
    assert!(m.calls.is_empty(), "no mesh: nothing to delete");
}

#[test]
fn the_var_table_starts_empty() {
    assert_eq!(var_table_new(), [0; 0x34]);
}

#[test]
fn the_client_lookup_turns_the_id_first() {
    struct Ids(Vec<String>);
    impl ClientObjects for Ids {
        fn server_to_client(&mut self, id: u32) -> u32 {
            self.0.push(format!("to client {id:#x}"));
            id | 0x8000_0000
        }
        fn sound_object(&mut self, client_id: u32) -> bool {
            self.0.push(format!("sound {client_id:#x}"));
            client_id == 0x8000_0077
        }
    }
    let mut c = Ids(Vec::new());
    assert!(client_sound_object(&mut c, ObjectId(0x77)));
    assert!(!client_sound_object(&mut c, ObjectId(0x78)));
    assert_eq!(c.0[..2], ["to client 0x77", "sound 0x80000077"]);
}

#[test]
fn the_sound_constructor_writes_the_expected() {
    let s = Sound::new(ObjectId(3));
    assert_eq!((s.active, s.positional, s.looping, s.volume, s.volume_variation, s.times), (1, 1, 0, 0x7f, 0, 3));
    assert_eq!((s.pitch_variation, s.fixed_variance, s.hours, s.generated_type), (0, 0x3f80_0000, 0, 0));
    assert_eq!((s.interval, s.interval_variation, s.min_distance, s.max_distance, s.continuous, s.random), (0, 0, 0x4120_0000, 0x41a0_0000, 0, 0));
    assert_eq!((s.random_position, s.random_range_x, s.random_range_y, s.sounds.len()), (0, 0, 0, 0));
}

// --- the server's ambient sound --------------------------------------------------------------

#[derive(Default)]
struct AmbientServer {
    message_asks: u32,
    list: Option<Vec<Player>>,
    sent: Vec<(u32, Vec<u8>)>,
}

impl Players for AmbientServer {
    fn sws_message(&mut self) -> bool {
        self.message_asks += 1;
        true
    }
    fn player_list(&mut self) -> Option<Vec<Player>> {
        self.list.clone()
    }
    fn send(&mut self, player: u32, frame: Vec<u8>) {
        self.sent.push((player, frame));
    }
}

const AMBIENT_AREA: u32 = 0x40;

fn ambient_server() -> AmbientServer {
    AmbientServer {
        list: Some(vec![
            Player { id: 1, creature: true, area: Some(ObjectId(AMBIENT_AREA)) },
            Player { id: 2, creature: true, area: Some(ObjectId(0x41)) },
            Player { id: 3, creature: false, area: Some(ObjectId(AMBIENT_AREA)) },
            Player { id: 4, creature: true, area: None },
            Player { id: 5, creature: true, area: Some(ObjectId(AMBIENT_AREA)) },
        ]),
        ..AmbientServer::default()
    }
}

fn ambient_frame(writer: u32, args: &[u32]) -> Vec<u8> {
    writer_frame(writer, args).unwrap()
}

#[test]
fn the_constructors_defaults() {
    let a = ServerAmbient::new(AMBIENT_AREA);
    assert_eq!((a.music_on, a.music_delay, a.music_day, a.music_night, a.battle_on, a.music_battle), (1, 5000, 2, 3, 0, 1));
    assert_eq!((a.ambient_on, a.ambient_day, a.ambient_night, a.ambient_day_volume, a.ambient_night_volume, a.area), (1, 1, 2, 0, 0, AMBIENT_AREA));
}

#[test]
fn only_the_areas_creature_players_are_told() {
    let a = ServerAmbient::new(AMBIENT_AREA);
    let mut s = ambient_server();
    assert_eq!(a.players_in_area(&mut s), [1, 5]);
    assert!(a.players_in_area(&mut AmbientServer::default()).is_empty());
}

#[test]
fn the_setters_that_compare_and_those_that_dont() {
    let mut a = ServerAmbient::new(AMBIENT_AREA);
    let mut s = ambient_server();
    // PlayMusic: no compare, the argument as it is.
    a.play_music(&mut s, 1);
    a.play_music(&mut s, 2);
    assert_eq!(a.music_on, 2);
    assert_eq!(s.sent, [(1, ambient_frame(ambient_writer::MUSIC, &[1, 1])), (5, ambient_frame(ambient_writer::MUSIC, &[5, 1])), (1, ambient_frame(ambient_writer::MUSIC, &[1, 2])), (5, ambient_frame(ambient_writer::MUSIC, &[5, 2]))]);
    assert_eq!(s.message_asks, 2);
    // SetMusicDelay: only a change.
    s.sent.clear();
    a.set_music_delay(&mut s, 5000);
    assert!(s.sent.is_empty());
    a.set_music_delay(&mut s, 2000);
    assert_eq!((a.music_delay, s.sent.len()), (2000, 2));
    // The day track never compares, the night track does; both send (day/night, track, b).
    s.sent.clear();
    a.set_music_day_track(&mut s, 2, 7);
    a.set_music_night_track(&mut s, 3, 7);
    assert_eq!(s.sent, [(1, ambient_frame(ambient_writer::MUSIC_TRACK, &[1, 1, 2, 7])), (5, ambient_frame(ambient_writer::MUSIC_TRACK, &[5, 1, 2, 7]))]);
    a.set_music_night_track(&mut s, 9, 0);
    assert_eq!((a.music_night, s.sent.last()), (9, Some(&(5, ambient_frame(ambient_writer::MUSIC_TRACK, &[5, 0, 9, 0])))));
    // Battle music and its track compare; the ambience on/off doesn't.
    s.sent.clear();
    a.play_battle_music(&mut s, 0);
    a.set_battle_music_track(&mut s, 1);
    assert!(s.sent.is_empty());
    a.play_battle_music(&mut s, 1);
    a.set_battle_music_track(&mut s, 4);
    a.play_ambient_sound(&mut s, 1);
    assert_eq!((a.battle_on, a.music_battle, s.sent.len()), (1, 4, 6));
    // The ambience tracks compare.
    s.sent.clear();
    a.set_ambient_day_track(&mut s, 1);
    a.set_ambient_night_track(&mut s, 2);
    assert!(s.sent.is_empty());
    a.set_ambient_night_track(&mut s, 6);
    assert_eq!(s.sent[0], (1, ambient_frame(ambient_writer::AMBIENCE_TRACK, &[1, 0, 6])));
}

#[test]
fn the_volumes_take_0_to_100() {
    let mut a = ServerAmbient::new(AMBIENT_AREA);
    let mut s = ambient_server();
    a.set_ambient_day_volume(&mut s, 101);
    a.set_ambient_day_volume(&mut s, -1);
    a.set_ambient_day_volume(&mut s, 0);
    assert!(s.sent.is_empty(), "out of range, or the same");
    a.set_ambient_day_volume(&mut s, 100);
    a.set_ambient_night_volume(&mut s, 64);
    assert_eq!((a.ambient_day_volume, a.ambient_night_volume), (100, 64));
    assert_eq!(s.sent[0], (1, ambient_frame(ambient_writer::AMBIENCE_VOLUME, &[1, 1, 100])));
    assert_eq!(s.sent[2], (1, ambient_frame(ambient_writer::AMBIENCE_VOLUME, &[1, 0, 64])));
}
