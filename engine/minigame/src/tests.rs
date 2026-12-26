use tsl_formats::gff::{Field, Gff, Struct, Value};
use tsl_world::gff::File;

use crate::objects::{NO_RESREF, resref};
use crate::world::{Cast, World};
use crate::{Callback, Gob, Host};

fn field(label: &str, value: Value) -> Field {
    Field { label: label.to_string(), value }
}

fn st(fields: Vec<Field>) -> Struct {
    Struct { id: 0, fields }
}

fn rr(text: &str) -> Value {
    Value::ResRef(tsl_formats::ResRef::new(text))
}

/// A host that hands out Gobs 100, 101, ... and logs what the minigame asks of it.
#[derive(Default)]
struct Scene {
    next: Gob,
    log: Vec<String>,
}

impl Host for Scene {
    fn new_object(&mut self, model: &str) -> Gob {
        self.next = self.next.max(99) + 1;
        self.log.push(format!("new {model} = {}", self.next));
        self.next
    }
    fn attach(&mut self, gob: Gob, parent: Gob, hook: Option<&str>, kind: u32) {
        self.log.push(format!("attach {gob} {parent} {hook:?} {kind}"));
    }
    fn attach_to_scene(&mut self, gob: Gob, scene: u32) {
        self.log.push(format!("scene {gob} {scene}"));
    }
    fn set_position(&mut self, gob: Gob, p: [f32; 3]) {
        self.log.push(format!("position {gob} {p:?}"));
    }
    fn play_animation(&mut self, gob: Gob, name: Option<&str>, speed: f32, flags: u32) -> bool {
        self.log.push(format!("play {gob} {name:?} {speed} {flags:#x}"));
        true
    }
    fn register_callback(&mut self, gob: Gob, event: &str, callback: Callback) {
        self.log.push(format!("callback {gob} {event} {callback:?}"));
    }
    fn delete_object(&mut self, gob: Gob) {
        self.log.push(format!("delete {gob}"));
    }
    fn part(&mut self, gob: Gob, name: &str) -> Option<u32> {
        (name == "modelhook").then_some(gob + 1000)
    }
    fn part_position(&mut self, part: u32) -> [f32; 3] {
        [part as f32, 0.0, 1.0]
    }
    fn run_script(&mut self, script: &str, object: u32) {
        self.log.push(format!("script {script} {object}"));
    }
    fn new_sound(&mut self, name: &str) -> u32 {
        self.log.push(format!("sound {name}"));
        7
    }
    fn sound_looping(&mut self, sound: u32) {
        self.log.push(format!("looping {sound}"));
    }
    fn area_scene(&mut self, area: u32) -> u32 {
        area + 1
    }
}

fn minigame_are(kind: u32) -> Vec<u8> {
    let models = Value::List(vec![st(vec![field("Model", rr("swoop01")), field("RotatingModel", Value::Byte(0))]), st(vec![field("Model", rr("swoopdrv"))]), st(vec![])]);
    let gun = st(vec![
        field("BankID", Value::Dword(1)),
        field("Gun_Model", rr("gun01")),
        field("Fire_Sound", rr("mgs_fire")),
        field(
            "Bullet",
            Value::Struct(Box::new(st(vec![
                field("Bullet_Model", rr("blt01")),
                field("Damage", Value::Dword(5)),
                field("Lifespan", Value::Float(2.0)),
                field("Rate_Of_Fire", Value::Float(0.5)),
                field("Speed", Value::Float(40.0)),
                field("Target_Type", Value::Dword(2)),
            ]))),
        ),
    ]);
    let player = st(vec![
        field("Models", models),
        field("Track", rr("trk01")),
        field("Camera", rr("cam01")),
        field("CameraRotate", Value::Byte(1)),
        field("Hit_Points", Value::Dword(30)),
        field("Max_HPs", Value::Dword(40)),
        field("Sphere_Radius", Value::Float(1.5)),
        field("Num_Loops", Value::Int(3)),
        field("Bump_Damage", Value::Int(2)),
        field("Minimum_Speed", Value::Float(20.0)),
        field("Maximum_Speed", Value::Float(80.0)),
        field("Accel_Secs", Value::Float(4.0)),
        field("TunnelXPos", Value::Float(3.0)),
        field("TunnelXNeg", Value::Float(-3.0)),
        field("Start_Offset_Y", Value::Float(0.5)),
        field("Target_Offset_Z", Value::Float(1.0)),
        field("Gun_Banks", Value::List(vec![gun])),
        field("Scripts", Value::Struct(Box::new(st(vec![field("OnHeartbeat", rr("k_beat")), field("OnDeath", rr("k_death"))])))),
        field("Sounds", Value::Struct(Box::new(st(vec![field("Engine", rr("mgs_engine")), field("Death", rr("mgs_accelpad"))])))),
    ]);
    let enemy = st(vec![field("Models", Value::List(vec![st(vec![field("Model", rr("enemy01"))])])), field("Track", rr("trk02")), field("Trigger", Value::Byte(1))]);
    let mg = st(vec![
        field("Type", Value::Dword(kind)),
        field("DoBumping", Value::Byte(1)),
        field("DOF", Value::Dword(9)),
        field("Music", rr("mus_race")),
        field("Near_Clip", Value::Float(200.0)),
        field("Far_Clip", Value::Float(0.5)),
        field("Player", Value::Struct(Box::new(player))),
        field("Mouse", Value::Struct(Box::new(st(vec![field("AxisX", Value::Dword(2)), field("FlipAxisX", Value::Byte(1))])))),
        field("Enemies", Value::List(vec![enemy, st(vec![field("Models", Value::List(vec![]))])])),
    ]);
    Gff { file_type: "ARE ".to_string(), root: st(vec![field("MiniGame", Value::Struct(Box::new(mg)))]) }.write()
}

#[test]
fn load_reads_the_minigame_struct_as_expected() {
    let bytes = minigame_are(1);
    let gff = File::new(&bytes).unwrap();
    let mut w = World { game: crate::play::new_game(&mut Scene::default(), 10), ..World::default() };
    let mut h = Scene::default();
    w.game.add_track_for_test();
    assert_eq!(w.load(&gff, &mut h), Ok(()));
    let g = &w.game;
    // Type 1: MovementPerSec's default is 6, LateralAccel's 60; the clip planes sorted; DOF 9 has a
    // bit above the third and is refused.
    assert_eq!((g.kind, g.movement, g.lateral, g.do_bumping, g.dof), (1, 6.0, 60.0, 1, 0));
    assert_eq!((g.near_clip, g.far_clip, g.view_angle), (0.5, 200.0, 65.0));
    assert_eq!(g.music_name, resref("mus_race"));
    assert_eq!((g.axis_x, g.axis_y), (-2, 0));
    let id = g.player.unwrap();
    let p = w.objects.get(id, Cast::Player).and_then(|o| o.player()).unwrap();
    // The two named models, the first not rotating (RotatingModel 0), the second rotating (default 1).
    assert_eq!(p.follower.models, vec![(100, false), (101, true)]);
    assert_eq!(p.follower.track, 102);
    assert_eq!((p.follower.hit_points, p.follower.max_hit_points, p.follower.radius, p.follower.loops, p.follower.bump_damage), (30, 40, 1.5, 3, 2));
    // Accel_Secs 4: (80 - 20) / 4.
    assert_eq!((p.min_speed, p.max_speed, p.acceleration), (20.0, 80.0, 15.0));
    assert_eq!((p.tunnel_positive, p.tunnel_negative), ([3.0, 0.0, 0.0], [-3.0, 0.0, 0.0]));
    assert_eq!((p.origin, p.offset, p.target_offset), ([0.0, 0.5, 0.0], [0.0, 0.5, 0.0], [0.0, 0.0, 1.0]));
    assert_eq!(p.follower.scripts[4], resref("k_beat"));
    assert_eq!(p.follower.scripts[6], resref("k_death"));
    assert_eq!(p.follower.scripts[0], NO_RESREF);
    assert_eq!((p.follower.engine, p.follower.death_sound), (Some(7), resref("mgs_accelpad")));
    // BankID 1: an empty slot 0, the bank at 1 with the bullet, the gun model and the fire sound.
    assert_eq!(p.follower.banks.len(), 2);
    assert_eq!(p.follower.banks[0], None);
    let bank = w.banks[p.follower.banks[1].unwrap()].as_ref().unwrap();
    assert_eq!((bank.bullet.damage, bank.bullet.speed, bank.bullet.rate_of_fire, bank.bullet.lifespan, bank.bullet.target_type), (5, 40.0, 0.5, 2.0, 2));
    assert_eq!((bank.bullet_model, bank.gun_model, bank.fire_sound), (resref("blt01"), resref("gun01"), resref("mgs_fire")));
    // The enemy with a track; the one without models was skipped.
    assert_eq!(g.enemies.len(), 1);
    let e = w.objects.follower(g.enemies[0]).unwrap();
    assert!(e.trigger);
    assert!(h.log.contains(&"looping 7".to_string()));
    // A swoop race's player needs no camera model: none was made.
    assert!(!h.log.iter().any(|l| l.contains("cam01")));
}

#[test]
fn a_turrets_player_hangs_its_camera_model() {
    let bytes = minigame_are(2);
    let gff = File::new(&bytes).unwrap();
    let mut w = World { game: crate::play::new_game(&mut Scene::default(), 10), ..World::default() };
    let mut h = Scene::default();
    assert_eq!(w.load(&gff, &mut h), Ok(()));
    assert_eq!(w.game.movement, 90.0);
    let p = w.objects.get(w.game.player.unwrap(), Cast::Player).and_then(|o| o.player()).unwrap();
    assert!(p.camera_rotate);
    assert!(h.log.iter().any(|l| l == "new cam01 = 103"));
    // Hung on the track's modelhook with the turret's attach type (2).
    assert!(h.log.iter().any(|l| l == "attach 103 102 Some(\"modelhook\") 2"));
}

#[test]
fn load_stops_without_a_player_track() {
    let mg = st(vec![field("Type", Value::Dword(1)), field("Player", Value::Struct(Box::new(st(vec![field("Models", Value::List(vec![st(vec![field("Model", rr("a"))])]))]))))]);
    let bytes = Gff { file_type: "ARE ".to_string(), root: st(vec![field("MiniGame", Value::Struct(Box::new(mg)))]) }.write();
    let mut w = World::default();
    assert_eq!(w.load(&File::new(&bytes).unwrap(), &mut Scene::default()), Err(crate::load::LoadError::NoTrack));
}

#[test]
fn the_track_hangs_the_models_and_starts_them() {
    let mut w = World::default();
    let mut h = Scene::default();
    let id = crate::follower::add_player(&mut w);
    w.objects.follower_mut(id).unwrap().add_model(&mut h, 5, true);
    w.objects.follower_mut(id).unwrap().add_model(&mut h, 6, false);
    // AddModel keeps a model once.
    w.objects.follower_mut(id).unwrap().add_model(&mut h, 5, false);
    assert_eq!(w.objects.follower(id).unwrap().models.len(), 2);
    h.log.clear();
    w.force_set_track(&mut h, id, 9, 1);
    assert_eq!(
        h.log,
        [
            "callback 9 starttrack StartTrack(0)",
            "attach 5 9 Some(\"modelhook\") 1",
            "position 5 [1009.0, 0.0, 1.0]",
            "attach 6 9 Some(\"modelhook\") 0",
            "position 6 [1009.0, 0.0, 1.0]",
        ]
    );
    // SetTrack with the same track changes nothing.
    h.log.clear();
    assert_eq!(w.set_track(&mut h, id, 9, 1), 9);
    assert!(h.log.is_empty());
    w.go(&mut h, id);
    assert_eq!(h.log.last().unwrap(), "play 9 Some(\"track\") 1 0x105");
    assert_eq!(w.objects.follower(id).unwrap().flags & 1, 1);
    h.log.clear();
    w.stop(&mut h, id);
    assert_eq!(h.log, ["play 9 Some(\"track\") 0 0x11"]);
    // A new track deletes the old.
    h.log.clear();
    w.force_set_track(&mut h, id, 11, 0);
    assert_eq!(h.log[0], "delete 9");
    w.start_track(&mut h, 11, id);
    assert_eq!(w.objects.player_mut(id).unwrap().track_start, [1011.0, 0.0, 1.0]);
}

#[test]
fn the_animation_events() {
    let mut w = World::default();
    let mut h = Scene::default();
    let id = crate::follower::add_enemy(&mut w);
    {
        let o = w.objects.get_mut(id, Cast::Any).unwrap();
        o.set_script_name(3, resref("k_anim"));
        o.set_script_name(9, resref("k_loop"));
        let f = o.follower_mut().unwrap();
        f.loops = -1;
    }
    w.on_anim_key(&mut h, 3, "Custom_Boost", id);
    let b = w.objects.get(id, Cast::Any).unwrap().base();
    assert_eq!((b.event_gob, b.event_name.as_str()), (3, "Boost"));
    w.on_anim_key(&mut h, 3, "loop", id);
    assert_eq!(h.log, ["script k_anim 0", "script k_loop 0"]);
    // A 1-loop follower finishes on its "loop" key: loops becomes 0 without replaying "track".
    w.objects.follower_mut(id).unwrap().loops = 1;
    w.objects.follower_mut(id).unwrap().track = 99;
    w.objects.follower_mut(id).unwrap().flags = 1;
    h.log.clear();
    w.on_anim_key(&mut h, 3, "LOOP", id);
    assert_eq!(w.objects.follower(id).unwrap().loops, 0);
    assert!(!h.log.iter().any(|l| l.starts_with("play 99")), "finished loop must not replay track: {:?}", h.log);
}

#[test]
fn the_banks_setters() {
    let mut b = crate::gunbank::GunBank::default();
    assert_eq!(b.set_speed(-1.0), 0.0);
    assert_eq!(b.set_lifespan(0.0), 0.0);
    assert_eq!(b.set_lifespan(2.0), 2.0);
    b.set_target_type(3);
    b.set_target_type(0x10);
    assert_eq!(b.bullet.target_type, 3);
    assert_eq!(b.set_horizontal_spread(-1.0), -1.0);
    assert_eq!(b.set_horizontal_spread(-2.0), -1.0);
    assert_eq!(b.set_vertical_spread(-1.0), -1.0);
    assert_eq!(b.set_sensing_radius(-1.0), 0.0);
    assert_eq!(b.set_inaccuracy(0.25), 0.25);
    assert!(b.is_targetting());
}

#[test]
fn the_games_lists() {
    let mut w = World::default();
    let mut h = Scene::default();
    assert_eq!(w.add_track(&resref("trk"), [1.0, 2.0, 3.0]), 0);
    assert_eq!(w.add_track(&resref("trk"), [9.0, 9.0, 9.0]), 0);
    assert_eq!(w.find_track(&resref("trk")).unwrap().position, [1.0, 2.0, 3.0]);
    assert!(w.track_at(1).is_none());
    let e = w.add_enemy(&mut h, &[resref("m")], &[true], &resref("trk"));
    assert_eq!(w.enemy_at(0), Some(e));
    assert!(h.log.iter().any(|l| l.starts_with("position") && l.ends_with("[1.0, 2.0, 3.0]")));
    let o = w.add_obstacle(&mut h, &resref("rock"), [0.0; 3]).unwrap();
    assert_eq!(w.obstacle_at(0), Some(o));
    assert!(w.remove_enemy(e));
    assert!(!w.remove_enemy(e));
    assert_eq!(w.clear_obstacles(&mut h), 1);
    assert_eq!(w.clear_tracks(), 1);
}

impl crate::game::MiniGame {
    /// The tracks Load's player and enemy name (AddTrack's, made by the area loader in the game).
    fn add_track_for_test(&mut self) {
        self.tracks.push(crate::game::Track { name: resref("trk01"), position: [1.0, 2.0, 3.0] });
    }
}

#[test]
fn the_behaviours_types_and_constructors() {
    use crate::behavior::{Behavior, BulletFlight, Fire, Track};
    let f = Fire::new(1, 2, 3);
    assert_eq!((f.sound, f.cooldown), (NO_RESREF, 0.0));
    assert_eq!(Behavior::Fire(f).kind(), 0xaaad);
    let t = Track::new(1, 2, 3, 4, false);
    assert_eq!((t.target, t.on_target, t.target_offset, t.target_radius), (4, false, [0.0; 3], 0.0));
    assert_eq!(Behavior::Track(t.clone()).kind(), 0xaaac);
    assert_eq!(Behavior::Track(Track { fires: true, ..t }).kind(), 0xaaaa);
    let b = crate::objects::Bullet { damage: 4, lifespan: 1.5, ..Default::default() };
    let flight = BulletFlight::new(9, 3, &b);
    assert_eq!((flight.owner, flight.shooter, flight.bullet.damage, flight.bullet.lifespan), (9, 3, 4, 1.5));
    assert_eq!(Behavior::Bullet(flight).kind(), 0xaaab);
    assert_eq!(crate::gunbank::new_bullet(), crate::objects::Bullet::default());
    assert_eq!(crate::gunbank::new_targetting(), crate::objects::Targetting::default());
    let mut w = World::default();
    let p = crate::follower::add_player(&mut w);
    let e = crate::follower::add_enemy(&mut w);
    assert_eq!((w.objects.get(p, Cast::Any).unwrap().target_kind(), w.objects.get(e, Cast::Any).unwrap().target_kind()), (1, 2));
}

/// A host with Gob records of its own is told each behaviour's kind (GetType) when Gob::SetBehavior sets it: the gun's Fire
/// behaviour (0xaaad) and the bullet's (0xaaab) in the order the engine sets them.
#[test]
fn set_behavior_tells_the_host_the_behaviours_kind() {
    use crate::behavior::{Behavior, BulletFlight, Fire};
    #[derive(Default)]
    struct Records(Vec<String>);
    impl Host for Records {
        fn set_behavior(&mut self, gob: Gob, behavior: Option<usize>) {
            self.0.push(format!("set {gob} {behavior:?}"));
        }
        fn set_behavior_kind(&mut self, gob: Gob, kind: u32) {
            self.0.push(format!("kind {gob} {kind:#x}"));
        }
    }
    let mut host = Records::default();
    let mut w = World::default();
    w.set_behavior(&mut host, 5, Behavior::Fire(Fire::new(5, 6, 7)));
    w.set_behavior(&mut host, 9, Behavior::Bullet(BulletFlight::new(9, 1, &crate::objects::Bullet::default())));
    assert_eq!(host.0, ["set 5 Some(0)", "kind 5 0xaaad", "set 9 Some(1)", "kind 9 0xaaab"]);
}

#[test]
fn the_bullet_copy_takes_its_floats_through_the_x87() {
    // : fld/fstp for +4, +8, and (a signaling NaN comes out quiet), mov for
    // the damage and the target type, operator= for the sound.
    let b = crate::objects::Bullet {
        damage: -3,
        speed: f32::from_bits(0x7f80_0001),
        rate_of_fire: f32::from_bits(0xff93_5984),
        lifespan: -0.0,
        target_type: 0x7f80_0001,
        unused: 0x7f93_5984,
        collision_sound: resref("mgs_hit"),
    };
    let c = b.copied();
    assert_eq!((c.damage, c.target_type, c.collision_sound), (-3, 0x7f80_0001, resref("mgs_hit")));
    assert_eq!([c.speed.to_bits(), c.rate_of_fire.to_bits(), c.lifespan.to_bits(), c.unused], [0x7fc0_0001, 0xffd3_5984, 0x8000_0000, 0x7fd3_5984]);
    let plain = crate::objects::Bullet { speed: 40.0, unused: 0x3f80_0000, ..Default::default() };
    assert_eq!(plain.copied(), plain);
}

mod area_walk {
    use super::*;

    #[derive(Default)]
    struct Area {
        /// (server id, creature, placeable, server creature word: None for no server creature, model, hit).
        objects: Vec<(u32, u32, u32, Option<u32>, u32, bool)>,
        behavior: bool,
        log: Vec<String>,
    }

    impl Area {
        fn at(&self, client: u32) -> &(u32, u32, u32, Option<u32>, u32, bool) {
            self.objects.iter().find(|o| o.0 + 0x1000 == client).unwrap()
        }
    }

    impl Host for Area {
        fn first_area_object(&mut self) -> Option<u32> {
            self.log.push("first".into());
            self.objects.first().map(|o| o.0)
        }
        fn next_area_object(&mut self, after: u32) -> Option<u32> {
            self.log.push(format!("next {after}"));
            let at = self.objects.iter().position(|o| o.0 == after)?;
            self.objects.get(at + 1).map(|o| o.0)
        }
        fn behavior(&mut self, gob: Gob, kind: u32) -> Option<u32> {
            self.log.push(format!("behavior {gob} {kind:#x}"));
            self.behavior.then_some(1)
        }
        fn server_to_client_id(&mut self, server: u32) -> u32 {
            self.log.push(format!("to client {server}"));
            server + 0x1000
        }
        fn client_object(&mut self, id: u32) -> u32 {
            self.log.push(format!("client {id}"));
            id
        }
        fn as_creature(&mut self, object: u32) -> u32 {
            self.log.push("as creature".into());
            self.at(object).1
        }
        fn as_placeable(&mut self, object: u32) -> u32 {
            self.log.push("as placeable".into());
            self.at(object).2
        }
        fn server_creature(&mut self, creature: u32) -> u32 {
            self.log.push("server creature".into());
            if self.objects.iter().any(|o| o.1 == creature && o.3.is_some()) { creature + 1 } else { 0 }
        }
        fn server_creature_word_11ac(&mut self, server: u32) -> u32 {
            self.log.push("word 11ac".into());
            self.objects.iter().find(|o| o.1 + 1 == server).and_then(|o| o.3).unwrap_or(0)
        }
        fn object_gob(&mut self, object: u32) -> Gob {
            self.log.push("object gob".into());
            self.objects.iter().find(|o| o.1 == object || o.2 == object).map_or(0, |o| o.4)
        }
        fn position(&mut self, gob: Gob) -> [f32; 3] {
            self.log.push(format!("position {gob}"));
            [1.0, 2.0, 3.0]
        }
        fn last_position(&mut self, gob: Gob) -> [f32; 3] {
            self.log.push(format!("last {gob}"));
            [0.0, 0.0, 1.0]
        }
        fn model_hit(&mut self, gob: Gob, from: [f32; 3], to: [f32; 3]) -> bool {
            self.log.push(format!("model hit {gob} {from:?} {to:?}"));
            self.objects.iter().any(|o| o.4 == gob && o.5)
        }
    }

    fn walk(area: &mut Area) -> Option<u32> {
        World::default().area_walk(area, 77)
    }

    #[test]
    fn an_empty_area_never_asks_the_bullet_for_its_behaviour() {
        let mut a = Area { behavior: true, ..Area::default() };
        assert_eq!(walk(&mut a), None);
        assert_eq!(a.log, ["first"]);
    }

    #[test]
    fn a_bullet_without_a_behaviour_ends_the_walk_at_the_first_object() {
        let mut a = Area { objects: vec![(5, 0, 0, None, 0, false), (6, 0, 0, None, 0, false)], ..Area::default() };
        assert_eq!(walk(&mut a), None);
        assert_eq!(a.log, ["first", "behavior 77 0xaaab"]);
    }

    /// Neither a creature nor a placeable: AsCreature, AsPlaceable, then on to the next. A creature whose server
    /// creature has set has no model asked for (AsCreature three times, GetServerCreature, the word).
    #[test]
    fn the_client_objects_that_are_not_models_are_passed_by() {
        let mut a = Area { behavior: true, objects: vec![(5, 0, 0, None, 0, false), (6, 600, 0, Some(1), 60, true)], ..Area::default() };
        assert_eq!(walk(&mut a), None);
        assert_eq!(
            a.log,
            [
                "first", "behavior 77 0xaaab", "to client 5", "client 4101", "as creature", "as placeable", "next 5", "behavior 77 0xaaab", "to client 6", "client 4102", "as creature", "as creature", "as creature",
                "server creature", "word 11ac", "next 6"
            ]
        );
    }

    /// A creature with no server creature, or one whose word is 0, gives its model (a fourth AsCreature); a placeable's model
    /// comes after AsCreature twice (the test, the branch) and AsPlaceable twice. The model's hit ends the walk with its
    /// object's id, after the position and the last position are read (the model asked from the last to the position).
    #[test]
    fn a_creatures_and_a_placeables_model_is_asked_whether_the_bullets_step_hits_it() {
        let mut a = Area { behavior: true, objects: vec![(5, 500, 0, Some(0), 50, false), (6, 0, 600, None, 60, true)], ..Area::default() };
        assert_eq!(walk(&mut a), Some(6));
        assert_eq!(
            a.log,
            [
                "first", "behavior 77 0xaaab", "to client 5", "client 4101", "as creature", "as creature", "as creature", "server creature", "word 11ac", "as creature", "object gob", "position 77", "last 77",
                "model hit 50 [0.0, 0.0, 1.0] [1.0, 2.0, 3.0]", "next 5", "behavior 77 0xaaab", "to client 6", "client 4102", "as creature", "as placeable", "as creature", "as placeable", "object gob",
                "position 77", "last 77", "model hit 60 [0.0, 0.0, 1.0] [1.0, 2.0, 3.0]"
            ]
        );
        // A creature with no server creature: GetServerCreature answers 0 and the model comes at once.
        let mut b = Area { behavior: true, objects: vec![(7, 700, 0, None, 70, true)], ..Area::default() };
        assert_eq!(walk(&mut b), Some(7));
        assert_eq!(&b.log[4..11], ["as creature", "as creature", "as creature", "server creature", "as creature", "object gob", "position 77"]);
    }

    /// An object with no client twin or whose model is none is passed by without reading the bullet's positions.
    #[test]
    fn an_object_without_a_model_does_not_read_the_bullets_positions() {
        let mut a = Area { behavior: true, objects: vec![(5, 0, 600, None, 0, false)], ..Area::default() };
        assert_eq!(walk(&mut a), None);
        assert!(!a.log.iter().any(|l| l.starts_with("position") || l.starts_with("last")));
        assert_eq!(a.log.last().unwrap(), "next 5");
    }
}

#[test]
fn turret_bullet_skips_spawn_frame_origin_ray_and_casts_world_hit_forward() {
    use crate::behavior::{Behavior, BulletFlight};
    #[derive(Default)]
    struct BulletHost {
        pos: [f32; 3],
        last: [f32; 3],
        world_hits: Vec<([f32; 3], [f32; 3])>,
        area_walked: u32,
        hit_checks: u32,
        deleted: Vec<Gob>,
    }
    impl Host for BulletHost {
        fn module_name(&mut self) -> String { "107PER".into() }
        fn position(&mut self, _: Gob) -> [f32; 3] { self.pos }
        fn last_position(&mut self, _: Gob) -> [f32; 3] { self.last }
        fn world_hit(&mut self, from: [f32; 3], to: [f32; 3]) -> bool {
            self.world_hits.push((from, to));
            true
        }
        fn area_walk_whole(&mut self, _: Gob) -> Option<Option<u32>> {
            self.area_walked += 1;
            Some(Some(0x99))
        }
        fn behavior(&mut self, _: Gob, _: u32) -> Option<u32> { Some(1) }
        fn part(&mut self, _: Gob, _: &str) -> Option<u32> { Some(1) }
        fn hit_check(&mut self, _: Gob, _: u32, _: [f32; 3], _: [f32; 3]) -> Option<crate::Hit> {
            self.hit_checks += 1;
            Some(crate::Hit::default())
        }
        fn delete_object(&mut self, gob: Gob) { self.deleted.push(gob); }
    }

    let mut w = World::default();
    w.game.kind = 2;
    let mut host = BulletHost { pos: [5.0, 14.0, 2.0], last: [0.0; 3], ..Default::default() };
    let bullet_gob = 42;
    w.set_behavior(&mut host, bullet_gob, Behavior::Bullet(BulletFlight::new(bullet_gob, 0, &Default::default())));
    w.add_bullet(bullet_gob);

    // Spawn frame (last == [0,0,0]): must NOT cast world_hit, area_walk, or hit_check_bullet.
    assert!(!w.hit_check_bullet(&mut host, bullet_gob, 7, 0));
    assert_eq!(host.hit_checks, 0);
    w.bullets_frame(&mut host);
    assert!(host.world_hits.is_empty());
    assert_eq!(host.area_walked, 0);
    assert_eq!(w.game.bullets.len(), 1);

    // Frame 2 (real flight segment): world_hit receives forward (from, to), deletes bullet & prunes behavior_gobs.
    host.last = [5.0, 14.0, 2.0];
    host.pos = [5.0, 18.0, 2.0];
    w.bullets_frame(&mut host);
    assert_eq!(host.world_hits, vec![([5.0, 14.0, 2.0], [5.0, 18.0, 2.0])]);
    assert_eq!(host.deleted, vec![bullet_gob]);
    assert!(w.game.bullets.is_empty());
    assert!(w.behavior_gobs.is_empty());
}

#[test]
fn track_unlimited_spread_reset_player_bump_accel_and_delete_game() {
    use crate::behavior::Track;
    use crate::objects::Targetting;
    #[derive(Default)]
    struct H {
        moved: Vec<(Gob, [f32; 3])>,
        deleted: Vec<Gob>,
        music_deleted: Vec<u32>,
    }
    impl Host for H {
        fn position(&mut self, gob: Gob) -> [f32; 3] {
            match gob {
                10 => [0.0, 0.0, 0.0],
                20 => [5.0, 5.0, 2.0],
                30 => [0.0, 0.5, 0.0],
                _ => [0.0; 3],
            }
        }
        fn last_position(&mut self, gob: Gob) -> [f32; 3] { self.position(gob) }
        fn set_position(&mut self, gob: Gob, p: [f32; 3]) { self.moved.push((gob, p)); }
        fn delete_object(&mut self, gob: Gob) { self.deleted.push(gob); }
        fn delete_music(&mut self, m: u32) { self.music_deleted.push(m); }
    }

    // Track with -1.0 horizontal/vertical spread ("any") stays on_target instead of clamping to -1 deg.
    let mut tr = Track::new(10, 1, 1, 20, true);
    tr.params = Targetting { horizontal_spread: -1.0, vertical_spread: -1.0, sensing_radius: 50.0, inaccuracy: 0.0 };
    let mut h = H::default();
    assert!(tr.track(&mut h, true, true));
    assert!(tr.on_target, "spread == -1.0 means unlimited spread");

    // reset_player preserves game.lateral and clears velocity/lean state.
    let mut w = World::default();
    w.game.kind = 1;
    w.game.lateral = 60.0;
    w.game.state = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    w.game.next = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    w.game.vertical = -20.0;
    let pid = w.objects.add(crate::world::Object::Player(Box::new(crate::follower::new_player())));
    w.game.player = Some(pid);
    w.objects.follower_mut(pid).unwrap().models.push((10, true));
    w.objects.follower_mut(pid).unwrap().radius = 1.0;
    w.reset_player(&mut h);
    assert_eq!(w.game.lateral, 60.0);
    assert_eq!(w.game.state, [0.0; 6]);
    assert_eq!(w.game.next, [0.0; 6]);
    assert_eq!(w.game.vertical, 0.0);

    // bump moves a 1-model player and skips model-less enemies with continue (not break).
    w.game.do_bumping = 1;
    let e_real = w.objects.add(crate::world::Object::Enemy(Box::new(crate::follower::new_follower(crate::objects::kind::ENEMY))));
    w.objects.follower_mut(e_real).unwrap().models.push((30, false));
    w.objects.follower_mut(e_real).unwrap().radius = 1.0;
    let e_empty = w.objects.add(crate::world::Object::Enemy(Box::new(crate::follower::new_follower(crate::objects::kind::ENEMY))));
    // e_empty is checked first (iterated in reverse) and has no model; e_real must still be bumped!
    w.game.enemies = vec![e_real, e_empty];
    let bumps = w.bump(&mut h, pid, false);
    assert_eq!(bumps, 1);
    assert!(h.moved.iter().any(|(g, _)| *g == 10), "1-model player must be moved on bump");

    // move_step with default Accel_Secs == -1.0 does not drive speed negative, and grounds vertical velocity.
    let mut p = crate::follower::new_player();
    p.follower.speed = 20.0;
    p.max_speed = 80.0;
    p.acceleration = -1.0;
    p.tunnel_negative = [-5.0, -5.0, 0.0];
    p.tunnel_positive = [5.0, 5.0, 5.0];
    let mut g = crate::game::MiniGame { kind: 1, vertical: -10.0, ..Default::default() };
    let mut globals = crate::game::Globals::default();
    p.move_step(&mut g, &mut h, &mut globals, 0.1);
    assert_eq!(p.follower.speed, 80.0);
    assert_eq!(g.vertical, 0.0, "vertical velocity must clamp on floor contact");

    // delete_game cleans bullets, explosions, banks, behaviors, behavior_gobs, and music.
    w.game.music = 5;
    w.add_bullet(77);
    w.delete_game(&mut h);
    assert!(w.game.bullets.is_empty());
    assert!(w.game.explosions.is_empty());
    assert!(w.banks.is_empty());
    assert!(w.behaviors.is_empty());
    assert!(w.behavior_gobs.is_empty());
    assert_eq!(w.game.music, 0);
    assert_eq!(h.music_deleted, vec![5]);
}
