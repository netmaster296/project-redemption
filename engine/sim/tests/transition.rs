//! Area transitions over the install's modules: every trigger and door that leads somewhere
//! (LinkedTo / LinkedToModule), and where tsl-sim's transition code says it leads. Without the
//! install it passes without checking anything.

use std::collections::BTreeMap;
use std::path::Path;

use tsl_formats::ResType;
use tsl_formats::bwm::Walkmesh;
use tsl_formats::lyt::Layout;
use tsl_formats::twoda::TwoDA;
use tsl_resman::{Kind as Source, ResMan};
use tsl_sim::Thing;
use tsl_sim::subarea::{Crossing, Mover, ScriptEvent, SubareaEvent};
use tsl_sim::transition::{Destination, Link, Outcome, Pending, Traveller, on_event};
use tsl_walkmesh::SurfaceMaterials;
use tsl_world::git::restype;
use tsl_world::gff::{File, Reader};
use tsl_world::talk::TalkTable;
use tsl_world::{Area, INVALID, ObjectId, ObjectIds, TableSet};

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

fn ext(e: &str) -> ResType {
    ResType::from_extension(e).expect("known extension")
}

fn resources(root: &Path, module: &str) -> ResMan {
    let mut res = ResMan::new(root);
    res.add("HD0:CHITIN", Source::KeyFile, 0).expect("chitin.key");
    let folder = root.join("modules");
    let exists = |name: String| folder.join(name).is_file();
    if exists(format!("{module}.mod")) {
        res.add(&format!("MODULES:{module}"), Source::Encapsulated, 2).expect("module");
    } else {
        res.add(&format!("MODULES:{module}"), Source::Image, 0).expect("module");
        if exists(format!("{module}_s.rim")) {
            res.add(&format!("MODULES:{module}_s"), Source::Image, 0).expect("module _s");
        }
    }
    res.add("OVERRIDE:", Source::Directory, 0).expect("override");
    res
}

fn area_name(res: &ResMan) -> Option<String> {
    let ifo = res.read("module", ext("ifo")).ok()??;
    let f = File::new(&ifo)?;
    let list = f.list(0, b"Mod_Area_list")?;
    let e = f.list_element(&list, 0)?;
    let name = f.resref(e, b"Area_Name", [0; 16]).1;
    Some(String::from_utf8_lossy(&name[..name.iter().position(|&b| b == 0).unwrap_or(16)]).to_ascii_lowercase())
}

fn modules(root: &Path) -> Vec<String> {
    let Ok(dir) = std::fs::read_dir(root.join("modules")) else { return Vec::new() };
    let mut modules: Vec<String> = dir
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase())
        .filter_map(|n| n.strip_suffix(".rim").or_else(|| n.strip_suffix(".mod")).map(str::to_string))
        .filter(|n| !n.ends_with("_s") && !n.ends_with("_dlg"))
        .collect();
    modules.sort();
    modules.dedup();
    modules
}

/// What a module's GIT holds that transitions read: its transitions and its objects' tags.
struct Loaded {
    git: tsl_world::Git,
}

fn load(root: &Path, module: &str, talk: &TalkTable) -> Option<Loaded> {
    let res = resources(root, module);
    let rules = TableSet::load(1, |name| res.read(name, ext("2da")).ok().flatten());
    let name = area_name(&res)?;
    let git = res.read(&name, ResType(restype::GIT)).ok()??;
    let git = Area::new(INVALID).load_git(&File::new(&git)?, false, &mut ObjectIds::default(), &res, talk, &rules);
    Some(Loaded { git })
}

#[test]
fn every_transition_and_where_it_leads() {
    let root = Path::new(INSTALL);
    let modules = modules(root);
    if modules.is_empty() {
        return;
    }
    let talk = TalkTable::new(std::fs::read(root.join("dialog.tlk")).expect("dialog.tlk"), None);
    let loaded: BTreeMap<String, Loaded> = modules.iter().filter_map(|m| Some((m.clone(), load(root, m, &talk)?))).collect();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut count = |what: String| *counts.entry(what).or_default() += 1;
    for (module, l) in &loaded {
        let leads = l
            .git
            .triggers
            .iter()
            .map(|t| ("trigger", tsl_sim::transition::Link::trigger(t), &t.object.tag, t.linked_to_flags))
            .chain(l.git.doors.iter().map(|d| ("door", tsl_sim::transition::Link::door(d), &d.object.tag, d.linked_to_flags)));
        for (kind, link, tag, flags) in leads {
            let (transition, to, to_module) = (link.transition, link.linked_to, link.linked_to_module);
            if to.is_empty() && to_module.is_empty() {
                continue;
            }
            let destination = tsl_sim::transition::Destination::of(to, to_module);
            let Some(destination) = destination else {
                count(format!("{kind} (a transition: {transition}) LinkedTo {:?} without LinkedToModule (no engine transition), flags {flags}", String::from_utf8_lossy(to)));
                continue;
            };
            let target = &destination.module;
            if target == module {
                count(format!("{kind} into its own module"));
            }
            let Some(there) = loaded.get(target) else {
                count(format!("{kind} into a module that isn't there ({target})"));
                continue;
            };
            let found = tsl_sim::transition::start_waypoint(there.git.waypoints.iter().map(|w| &w.object.tag), &destination.tag);
            let door = there.git.doors.iter().any(|d| d.object.tag.eq_ignore_ascii_case(&destination.tag));
            count(format!(
                "{kind} (a transition: {transition}, flags {flags}) into another module: {}",
                match (found.is_some(), door) {
                    (true, _) => "a waypoint of that tag",
                    (false, true) => "no waypoint, a door of that tag (the entry point)",
                    (false, false) => "no waypoint or door of that tag (the entry point)",
                }
            ));
            if found.is_none() {
                println!("{module} {kind} {:?} -> {target} {:?}: no waypoint of that tag", String::from_utf8_lossy(tag), String::from_utf8_lossy(&destination.tag));
            }
        }
    }
    for (what, n) in &counts {
        println!("{n:5}  {what}");
    }
    assert!(counts.keys().any(|k| k.contains("a waypoint of that tag")));
}

/// The module's area placed by tsl-sim, and ranges.2da's trap radius.
fn placed_area(root: &Path, module: &str, talk: &TalkTable) -> Option<(tsl_sim::Area<tsl_walkmesh::Area>, f32)> {
    let res = resources(root, module);
    let rules = TableSet::load(1, |name| res.read(name, ext("2da")).ok().flatten());
    let name = area_name(&res)?;
    let (are, git, lyt) = (res.read(&name, ext("are")).ok()??, res.read(&name, ResType(restype::GIT)).ok()??, res.read(&name, ext("lyt")).ok()??);
    let surfacemat = TwoDA::parse(&res.read("surfacemat", ext("2da")).ok()??).ok()?;
    let layout = Layout::parse(&lyt).ok()?;
    let walkmesh = tsl_walkmesh::Area::new(&layout, SurfaceMaterials::from_2da(&surfacemat), |room| {
        res.read(room.as_str(), ext("wok"))?.map(|data| Walkmesh::parse(&data)).transpose()
    })
    .ok()?;
    let mut header = Area::new(INVALID);
    header.load_header(&File::new(&are)?, 0, talk);
    let mut loaded = header.load_git(&File::new(&git)?, false, &mut ObjectIds::default(), &res, talk, &rules);
    let mut area = tsl_sim::Area::new(header, walkmesh);
    area.place(&mut loaded, &rules, &|name, restype| res.read(name, restype).ok().flatten());
    Some((area, tsl_sim::trigger::trap_radius(&rules)))
}

const PLAYER: ObjectId = ObjectId(0x7f00_0001);

fn traveller() -> Traveller {
    Traveller { id: PLAYER, player: true, leader: true, dead: false, party: true, hit_points: 10 }
}

/// The party's leader walks onto 203tel's transition trigger to 204tel (the client's movement:
/// the crossing worked out, transitions off): it enters the trigger (0xc), whose handler starts
/// the transition and, on its second event, sends the party to 204tel's waypoint
/// "from_203tel"; there the player arrives on the walkmesh and the followers around them.
#[test]
fn walking_onto_a_transition_trigger_leads_to_the_next_module() {
    let root = Path::new(INSTALL);
    let Ok(talk) = std::fs::read(root.join("dialog.tlk")) else { return };
    let talk = TalkTable::new(talk, None);
    let (mut area, trap_radius) = placed_area(root, "203tel", &talk).expect("203tel");
    let (id, corners) = area
        .things()
        .find_map(|t| match t {
            Thing::Trigger(t) if t.object.tag == b"to_204tel" => {
                Some((t.object.id, t.indices.iter().map(|i| t.points[i.unwrap() as usize].map(f32::from_bits)).collect::<Vec<_>>()))
            }
            _ => None,
        })
        .expect("the trigger to 204tel");
    let n = corners.len() as f32;
    let inside = corners.iter().fold([0.0f32; 3], |s, c| [s[0] + c[0] / n, s[1] + c[1] / n, s[2] + c[2] / n]);
    let outside = [inside[0] + 12.0, inside[1] + 12.0, inside[2]];
    let mover = Mover { id: PLAYER, subareas: &[], party: true, leader: true };
    let moved = area.update_subareas_on_move_to(&mover, outside, inside, Crossing::Walked, false, trap_radius).expect("subareas");
    assert!(moved.changed && moved.subareas.as_deref() == Some(&[id][..]), "{moved:?}");
    assert_eq!(moved.events, vec![SubareaEvent { event: ScriptEvent::Entered, subarea: id, creature: PLAYER }]);
    let Some(Thing::Trigger(t)) = area.get(id) else { panic!() };
    let mut pending = Pending::default();
    let link = Link::trigger(t);
    let Outcome::Starting { id: pending_id } = on_event(&link, Some(&traveller()), false, true, 0, &mut pending) else { panic!("no start") };
    let go = on_event(&link, Some(&traveller()), false, true, pending_id, &mut pending);
    let destination = Destination { module: "204tel".into(), tag: b"from_203tel".to_vec() };
    assert_eq!(go, Outcome::Go(destination.clone()));
    // Walking on inside it: nothing more.
    let again = area.update_subareas_on_move_to(&Mover { subareas: &[id], ..mover }, inside, [inside[0] + 0.1, inside[1], inside[2]], Crossing::Walked, false, trap_radius);
    assert!(again.expect("subareas").events.is_empty());

    let (there, _) = placed_area(root, &destination.module, &talk).expect("204tel");
    let waypoints = there.things().filter_map(|t| match t {
        Thing::Waypoint(w) => Some(&w.object),
        _ => None,
    });
    let (start, facing) = tsl_sim::transition::arrival(waypoints, &destination.tag, ([0.0; 3], [1.0, 0.0, 0.0]));
    assert_ne!(start, [0.0; 3], "the waypoint");
    let pc = tsl_walkmesh::Walker::new(PLAYER.0, 0.35, 0.5, 1.6);
    let at = there.arrive(&pc, start);
    assert!(tsl_walkmesh::compute_height(&there.walkmesh, at, true, None).is_ok_and(|(_, found)| found.room.is_some()), "{at:?} on the walkmesh");
    for slot in 0..2 {
        let follower = tsl_walkmesh::Walker::new(PLAYER.0 + 1 + slot as u32, 0.35, 0.5, 1.6);
        let spot = there.follower(&follower, at, facing, slot);
        let d = ((spot[0] - at[0]).powi(2) + (spot[1] - at[1]).powi(2)).sqrt();
        assert!(d < 12.0, "follower {slot} at {spot:?}, {d} from the leader");
    }
}

/// 203tel's door to 209tel: the party's leader standing in its outline gets the door's click
/// (0x1e), whose handler sends the party to 209tel.
#[test]
fn standing_in_a_transition_doors_outline_clicks_it() {
    let root = Path::new(INSTALL);
    let Ok(talk) = std::fs::read(root.join("dialog.tlk")) else { return };
    let talk = TalkTable::new(talk, None);
    let (mut area, trap_radius) = placed_area(root, "203tel", &talk).expect("203tel");
    let id = area
        .things()
        .find_map(|t| match t {
            Thing::Door(d) if d.linked_to_module == b"209tel" => Some(d.object.id),
            _ => None,
        })
        .expect("the door to 209tel");
    let outline = *area.door_outlines.get(&id).expect("its outline");
    let side = |a: [f32; 3], b: [f32; 3]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
    println!("the door's outline: {} by {}", side(outline[0], outline[1]), side(outline[1], outline[2]));
    let inside = [(outline[0][0] + outline[2][0]) / 2.0, (outline[0][1] + outline[2][1]) / 2.0, outline[0][2]];
    let mover = Mover { id: PLAYER, subareas: &[], party: true, leader: true };
    let moved = area.update_subareas_on_move_to(&mover, inside, inside, Crossing::Walked, false, trap_radius).expect("subareas");
    assert_eq!(moved.events, vec![SubareaEvent { event: ScriptEvent::Clicked, subarea: id, creature: PLAYER }]);
    // A follower in the party gets no event and keeps its subareas; a creature outside the party
    // gets one whose type is never set.
    let follower = area.update_subareas_on_move_to(&Mover { leader: false, ..mover }, inside, inside, Crossing::Walked, false, trap_radius).expect("subareas");
    assert!(!follower.changed && follower.events.is_empty());
    let stranger = area.update_subareas_on_move_to(&Mover { party: false, leader: false, ..mover }, inside, inside, Crossing::Walked, false, trap_radius).expect("subareas");
    assert_eq!(stranger.events[0].event, ScriptEvent::Unset);
    let Some(Thing::Door(d)) = area.get(id) else { panic!() };
    let mut pending = Pending::default();
    let link = Link::door(d);
    let Outcome::Starting { id: pending_id } = on_event(&link, Some(&traveller()), false, true, 0, &mut pending) else { panic!("no start") };
    assert_eq!(
        on_event(&link, Some(&traveller()), false, true, pending_id, &mut pending),
        Outcome::Go(Destination { module: "209tel".into(), tag: b"from_203tel".to_vec() })
    );
}

/// The subarea functions answer (never decline) over every module's placed area: at the centre
/// of every trigger, encounter and door outline, and on a walk to it from 10 m off.
#[test]
fn subareas_answer_on_every_module() {
    let root = Path::new(INSTALL);
    let Ok(talk) = std::fs::read(root.join("dialog.tlk")) else { return };
    let talk = TalkTable::new(talk, None);
    let (mut areas, mut probes, mut found, mut crossed) = (0, 0, 0, 0);
    for module in modules(root) {
        let Some((mut area, trap_radius)) = placed_area(root, &module, &talk) else { continue };
        areas += 1;
        let centres: Vec<[f32; 3]> = area
            .subareas
            .iter()
            .filter_map(|id| {
                let corners: Vec<[f32; 3]> = match area.get(*id)? {
                    Thing::Trigger(t) => t.indices.iter().filter_map(|i| t.points.get((*i)? as usize)).map(|p| p.map(f32::from_bits)).collect(),
                    Thing::Encounter(e) => e.indices.iter().filter_map(|i| e.points.get((*i)? as usize)).map(|p| p.map(f32::from_bits)).collect(),
                    Thing::Door(_) => area.door_outlines.get(id)?.to_vec(),
                    _ => return None,
                };
                let n = corners.len().max(1) as f32;
                Some(corners.iter().fold([0.0f32; 3], |s, c| [s[0] + c[0] / n, s[1] + c[1] / n, s[2] + c[2] / n]))
            })
            .collect();
        for centre in centres {
            probes += 1;
            let mut at = Vec::new();
            let any = area.subareas_at(centre, trap_radius, &mut at);
            assert!(any.is_ok(), "{module}: declined at {centre:?}");
            found += at.len();
            let mut list = Vec::new();
            let from = [centre[0] + 10.0, centre[1] - 3.0, centre[2]];
            assert!(tsl_sim::subarea::subareas_crossed(&area, from, centre, &mut list).is_ok(), "{module}: declined");
            crossed += list.len();
        }
    }
    println!("{areas} areas, {probes} subarea centres: {found} subareas holding them, {crossed} crossed on the way");
    assert!(probes > 0 && found > 0);
}
