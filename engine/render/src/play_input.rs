//! --play's mouse and keys as the game's client has them
//! over tsl-sim's simulation (playsim.rs): the lib's pick.rs and input.rs do the client's
//! rules, this file feeds them the simulation's objects and sends what they decide.
//!
//! - **Each frame**: the passive selection's in-range list about the
//! player, then the object under the mouse (the camera's ray through it, the rooms, the
//! objects' Gobs, the sticky mouse) and HandleMouseOver's cursor; UpdateStickyTarget's reticle
//! on it (`reticle`, the HUD's to draw).
//! - **A left click** the GUI didn't take: select-then-act ([`input::Clicks`]).
//! The act is the target's first default action (GetDefaultActions), whose message
//! ([`input::frame`]) goes through tsl-sim's player-to-server handlers
//! (`Runner::handle_client_frame`, tsl-net's lift of HandlePlayerToServerInputMessage), so the
//! server's action queue does what the game's does with it.
//! - **The server moving the player**: the actions those messages queue (the walk to a door
//! to a creature to talk, the attack's approach) move the simulation's player creature; while
//! they do, --play's player follows the simulation (motion.rs `server_move`) instead of the
//! simulation following --play (`PlaySim::sync_player`), as the game's client shows the
//! server's position. A drive key clears the player's actions first (ProcessInput's drive).
//! - **Doors** the simulation opens or closes (a click's 6/3) open and close in --play's
//! walking world too (its walkmesh), matched by position.

use std::collections::HashMap;
use std::path::Path;

use glam::{Vec2, Vec3};
use tsl_render::camera::Camera;
use tsl_render::input::{self, Clicks, Context, KeyMap, Released, Run};
use tsl_render::pick::{self, INVALID, PickKind, PickObject, Sticky};
use tsl_render::player::World;
use tsl_render::scene::Scene;
use tsl_render::window::Play;
use tsl_sim::Thing;
use tsl_world::ObjectId;
use tsl_world::rules::{Table, int_value};

use crate::playsim::PlaySim;

/// The currently controlled party leader (falls back to `sim.pc` when party slots are empty).
pub(crate) fn active_leader(sim: &PlaySim) -> u32 {
    crate::menu_data::party(&sim.runner).first().copied().unwrap_or(sim.pc)
}

/// answer for `id` as `see_all` found it this frame; for an object it did not
/// look at, the game's line of sight over the server's rooms alone (no scene at hand).
fn sight_of(seen: &HashMap<u32, bool>, sim: &PlaySim, play: &Play, id: u32) -> bool {
    if let Some(&s) = seen.get(&id) {
        return s;
    }
    let Some(area) = play.world.ground(sim.runner.server.area.as_ref()).sim() else { return true };
    crate::hud_builders_sim::sees(sim, None, &area.walkmesh, (active_leader(sim), play.player.pos), id)
}

/// The network player tsl-sim's handlers take the frames from (the simulation has one).
pub(crate) const PLAYER: u32 = 1;
/// eye height: the player's position 1.5 up (the target's is its virtual method
/// [`PlayInput::see_height`]).
const SEE_HEIGHT: f32 = 1.5;

const MINE_TUTORIAL: u8 = 2;
const BASH_TUTORIAL: u8 = 0x21;
const BASH_HOLD: &str = "the door's bash";

pub struct PlayInput {
    /// The tutorial windows the client's own code asked for since the overlay last took them ((kind
    /// OBJECT_INVALID, OBJECT_INVALID, 0): DoPassiveSelection's enemy sighted 0x15 at, the HUD's callbacks')
    /// with where each was asked.
    pub tutorials: Vec<(u8, &'static str)>,
    pub tutorial_gate: crate::tutorial_window::Gate,
    pub keys: KeyMap,
    pub clicks: Clicks,
    /// The cursor HandleMouseOver set (input::cursor) and whether the left button is held.
    pub cursor: u32,
    pub pressed: bool,
    /// DoPassiveSelection's in-range list, ids by the angle from the player's facing.
    pub list: Vec<u32>,
    /// Where the mouse's ray met the scene.
    pub point: Option<Vec3>,
    /// UpdateStickyTarget's reticle on the object under the mouse: the HUD's to draw.
    pub reticle: Option<pick::Reticle>,
    /// The simulation's doors' states as last mirrored into --play's walking world.
    doors: HashMap<u32, u8>,
    /// The simulation's placeables as last mirrored (id, where), and the module they are of: a placeable the
    /// simulation destroys (an opened door's invisible blocker, a bashed crate) is destroyed in the walking world
    /// too, or its static box goes on blocking every walk and route there.
    placeables: HashMap<u32, Vec3>,
    /// The simulation's doors as last mirrored (id, where): a door it destroys leaves the walking world too.
    door_at: HashMap<u32, Vec3>,
    mirrored_module: String,
    /// The hover and cursor last printed.
    said: (u32, u32),
    /// The player's position and facing as synced before the simulation's frame.
    synced: Option<(Vec3, f32)>,
    /// The client's combat mode (CClientExoApp::SetCombatMode from the player
    /// creature's CSWCCreature::SetCombatMode): on with an attack, off with F
    /// (0xf0), and UpdateCombatMode's per-frame rule.
    pub combat_mode: bool,
    /// : the time the player has driven with a target (input::drive_drops_target).
    drive_timer: f32,
    /// ProcessInput's drive hold.
    drive_hold: f32,
    /// The hold's lines said for this press (1: the wait, 2: "clears nothing").
    drive_hold_said: u8,
    /// Mouse look (the right button held; client option bit 1, which inverts it
    /// taken as clear): no pick, no cursor but the default, no reticle, no scene clicks.
    pub looking: bool,
    pub passive: input::Passive,
    /// swkotor2.ini's [Autopause Options].
    pub autopause: input::Autopause,
    pub auto_paused: input::AutoPaused,
    /// The viewer's pause on the last frame (its unpause is the pause key's).
    was_paused: bool,
    /// The other party members' client combat modes ( bit 0; the player character's is
    /// `combat_mode`).
    pub member_combat: HashMap<u32, bool>,
    pub prompt: tsl_render::hud_callbacks::Prompt,
    /// The client's CRT rand for PlayCharacterSelectSound (the scene's own stream is the
    /// animations'; the first draw of a run is what a fresh game's would be: seed 1).
    pub rand: tsl_render::grass::MsvcRand,
    /// Why the last hover found nothing under the mouse (the ray's tests, the sticky mouse), for the log.
    pub nothing_why: String,
    /// answers this frame (`see_all`), by object.
    pub seen: HashMap<u32, bool>,
    /// Per-object LOS cache `(player_pos, target_pos, door_state_sig, seen)` for `see_all`
    /// so stationary/barely-moved objects reuse their exact scene LOS result between staggered
    /// refreshes while invalidating immediately on movement (`>= 0.25 m`) or any door state change.
    seen_cache: HashMap<u32, (Vec3, Vec3, u64, bool)>,
    seen_module: String,
    seen_tick: u32,
    /// Per-frame cached `PlayInput::objects(sim)` snapshot keyed by `(sim_frame, pc, area_id)`
    /// so `see_all -> passive`, `hover`, and `select_frame` scan the area list once per frame
    /// instead of three times.
    frame_objects: Vec<PickObject>,
    frame_objects_key: (u64, u32, u32),
    /// Static `placeables.2da` lookup cache (`row -> (hostile, see_through, use_search)`), keyed
    /// by `(rules_ptr, row)` to avoid ~1,350 string-column 2DA lookups per frame.
    placeable_2da_cache: HashMap<(usize, i32), (bool, bool, Option<bool>)>,
    /// The line saying a route (G, a drive's `goto=`) holds the player against the server's move
    /// was printed for this hold (`follow_server`).
    route_held: bool,
    /// Action-bar notice queued by `Effect::Notice` (AI combat style descriptions, lightsaber form
    /// descriptions, etc.) to display in `LBL_ACTIONDESC` for `seconds`.
    pub pending_notice: Option<(u32, f32)>,
    /// When `true` (Redeemed HUD hides vanilla target brackets/reticle), hovering a non-hostile
    /// interactable immediately displays its direct action cursor (`Use`/`Open`/`Talk`) for
    /// single-click interaction.
    pub single_click_interact: bool,
}

/// What a frame's DoPassiveSelection and UpdateCombatMode did, for the caller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selected {
    /// The target changed.
    pub changed: bool,
    pub target: Option<u32>,
    /// SetAutoPaused(1, reason) paused the game: SetPausedByCombat(1, reason, 0).
    pub autopause: Option<u8>,
    /// call this frame, for the party leader's LookAt (the scene applies it).
    pub indicate: Option<input::Indicate>,
}

impl PlayInput {
    /// keymap.2da (override, then chitin) and swkotor2.ini's [Keymapping].
    pub fn new(game: &Path) -> PlayInput {
        let mut res = tsl_resman::ResMan::new(game);
        let _ = res.add("HD0:CHITIN", tsl_resman::Kind::KeyFile, 0);
        let _ = res.add("OVERRIDE:", tsl_resman::Kind::Directory, 0);
        let bytes = tsl_formats::ResType::from_extension("2da").and_then(|t| res.read("keymap", t).ok().flatten());
        let keys = input::load_keymap(game, bytes);
        let ini = std::fs::read_to_string(game.join("swkotor2.ini")).unwrap_or_default();
        PlayInput {
            tutorials: Vec::new(),
            tutorial_gate: Default::default(),
            keys,
            clicks: Clicks::default(),
            cursor: input::cursor::DEFAULT,
            pressed: false,
            list: Vec::new(),
            point: None,
            reticle: None,
            doors: HashMap::new(),
            placeables: HashMap::new(),
            door_at: HashMap::new(),
            mirrored_module: String::new(),
            said: (INVALID, 0),
            synced: None,
            combat_mode: false,
            drive_timer: 0.0,
            drive_hold: -1.0,
            drive_hold_said: 0,
            looking: false,
            passive: input::Passive::default(),
            autopause: input::Autopause::from_ini(&ini),
            auto_paused: input::AutoPaused::default(),
            was_paused: false,
            member_combat: HashMap::new(),
            prompt: Default::default(),
            rand: tsl_render::grass::MsvcRand::seed(1),
            nothing_why: String::new(),
            seen: HashMap::new(),
            route_held: false,
            pending_notice: None,
            single_click_interact: false,
            seen_cache: HashMap::new(),
            seen_module: String::new(),
            seen_tick: 0,
            frame_objects: Vec::new(),
            frame_objects_key: (u64::MAX, INVALID, 0),
            placeable_2da_cache: HashMap::new(),
        }
    }

    /// CClientExoAppInternal::DoPassiveSelection then UpdateCombatMode, once a frame (MainLoop,
    /// input class 0 or 4: no conversation, no menu): the target kept, dropped or chosen anew
    /// (input::passive_selection over the in-range list and pick.rs's cone), the party's client
    /// combat modes from their server creatures' targets (input::update_combat_mode). `paused`
    /// is GetPausedByCombat.
    pub fn select_frame(&mut self, sim: &PlaySim, play: &Play, paused: bool, dt: f32) -> Selected {
        self.ensure_frame_objects(sim);
        let objects = std::mem::take(&mut self.frame_objects);
        let at = play.player.pos;
        let facing = Vec3::new(play.player.facing.cos(), play.player.facing.sin(), 0.0);
        self.list = pick::in_range(at, facing, &objects);
        let cone = pick::cone(at, facing, &objects);
        let entries: Vec<input::PassiveEntry> = self
            .list
            .iter()
            .filter_map(|&id| {
                let o = objects.iter().find(|o| o.id == id)?;
                let (creature, trigger) = match &o.kind {
                    PickKind::Creature { .. } => (true, None),
                    // : a trap trigger's mine shown (triggers MINE_SIGHTED autopause when detected).
                    PickKind::Trigger { trap, .. } => (false, Some(*trap)),
                    _ => (false, None),
                };
                Some(input::PassiveEntry { id, creature, hostile: pick::is_hostile(&o.kind), trigger })
            })
            .collect();
        let exists = |id: u32| id != INVALID && objects.iter().any(|o| o.id == id);
        let hostile = |id: u32| objects.iter().find(|o| o.id == id).is_some_and(|o| pick::is_hostile(&o.kind));
        let down = |id: u32| {
            let c = sim.runner.creature_of(id)?;
            // dispatch table (taken as below 1 hit point, as `object`'s dead) or a party member
            // at 0 hit points or fewer: the same test here.
            Some((c.data.object.current_hit_points() as i32) < 1)
        };
        let seen = &self.seen;
        let mut sight = |id: u32| objects.iter().any(|o| o.id == id) && sight_of(seen, sim, play, id);
        let before = self.clicks.target;
        let mut w = input::PassiveWorld { exists: &exists, hostile: &hostile, down: &down, sight: &mut sight };
        let passed = input::passive_selection(&mut self.passive, &entries, &cone, before, self.combat_mode, paused, self.auto_paused.waiting(), &self.autopause, dt, &mut w);
        self.frame_objects = objects;
        self.clicks.target = passed.target;
        if passed.tutorial {
            self.tutorials.push((0x15, "DoPassiveSelection: an enemy sighted"));
        }
        let mut out = Selected { changed: passed.target != before, target: (passed.target != INVALID).then_some(passed.target), autopause: None, indicate: passed.indicate };
        if out.changed {
            let how = if passed.sighted { "an enemy sighted" } else if passed.target == INVALID { "nothing to select" } else { "the passive selection" };
            let what = if passed.target == INVALID { "none".to_string() } else { describe(sim, passed.target) };
            println!("ui: target {what} ({how}, DoPassiveSelection)");
        }
        // LookAt by party member 0 (play_ui.rs applies it to the scene's head turn).
        if let Some(i) = passed.indicate
            && i.look
        {
            println!("ui: the party leader looks at {} (look={}, sighted={})", describe(sim, i.object), i.look as u8, i.sighted as u8);
        }
        if let Some(reason) = passed.autopause {
            let name = if reason == input::autopause::ENEMY_SIGHTED { "Enemy Sighted" } else { "Mine Sighted" };
            out.autopause = self.auto_pause(reason, name, paused);
        }
        // UpdateCombatMode over the party (ordered by active client slots, leader first).
        use tsl_combat::creature_field as f;
        let party = crate::menu_data::party(&sim.runner);
        let leader = party.first().copied().unwrap_or(sim.pc);
        let members: Vec<input::MemberCombat> = party
            .iter()
            .map(|&id| input::MemberCombat {
                id,
                combat_mode: if id == leader { self.combat_mode } else { self.member_combat.get(&id).copied().unwrap_or(false) },
                last_attack_target: tsl_sim::combat::field(&sim.runner, id, f::LAST_ATTACK_TARGET),
                second_target: tsl_sim::combat::field(&sim.runner, id, f::SECOND_TARGET),
                attacker_when_down: tsl_sim::combat::field(&sim.runner, id, f::ATTACKER_WHEN_DOWN),
                // The party data's : the active leader's is the target DoPassiveSelection just wrote
                // the followers' aren't modelled (INVALID).
                target: if id == leader { passed.target } else { INVALID },
            })
            .collect();
        // A missing field reads 0 in tsl-sim; the game's "none" is OBJECT_INVALID.
        let members: Vec<input::MemberCombat> = members
            .into_iter()
            .map(|m| {
                let fix = |v: u32| if v == 0 { INVALID } else { v };
                input::MemberCombat { last_attack_target: fix(m.last_attack_target), second_target: fix(m.second_target), attacker_when_down: fix(m.attacker_when_down), ..m }
            })
            .collect();
        let area = sim.runner.server.area.as_ref();
        let dead = |id: u32| -> Option<bool> { area?.get(ObjectId(id)).map(|t| (t.object().current_hit_points() as i32) < 1) };
        let hostile_creature = |id: u32| -> Option<bool> {
            area?.creature(ObjectId(id))?;
            Some(sim.runner.reputation(id, leader).is_some_and(|r| r <= 10))
        };
        let locked = |id: u32| match area.and_then(|a| a.get(ObjectId(id))) {
            Some(Thing::Door(d)) => d.locked != 0,
            Some(Thing::Placeable(p)) => p.locked != 0,
            _ => false,
        };
        let (modes, reset) = input::update_combat_mode(&members, self.passive.dead_keep, &input::CombatWorld { dead: &dead, hostile_creature: &hostile_creature, locked: &locked });
        if std::env::var_os("TSL_HUD_TRACE").is_some() {
            for (m, on) in members.iter().zip(&modes) {
                if m.combat_mode != *on {
                    eprintln!("hud: UpdateCombatMode {:#x}: {m:x?} dead {:?} {:?} {:?} -> {on}", m.id, dead(m.last_attack_target), dead(m.second_target), dead(m.attacker_when_down));
                }
            }
        }
        if reset {
            self.passive.enemy_timer = -1.0;
        }
        for (m, on) in members.iter().zip(modes) {
            let was = m.combat_mode;
            if m.id == leader {
                self.combat_mode = on;
            } else {
                self.member_combat.insert(m.id, on);
            }
            if was != on {
                println!("ui: {} combat mode {} (UpdateCombatMode)", describe(sim, m.id), if on { "on" } else { "off" });
            }
        }
        out
    }

    /// What the client knows of a simulation object (pick.rs's PickObject), as the server's
    /// fields give it.
    pub fn object(sim: &PlaySim, id: u32) -> Option<PickObject> {
        let runner = &sim.runner;
        let leader = active_leader(sim);
        let thing = runner.server.area.as_ref()?.get(ObjectId(id))?;
        let mut position = Vec3::from(thing.object().position());
        let kind = match thing {
            Thing::Creature(c) => {
                let dead = (c.data.object.current_hit_points() as i32) < 1;
                // GetAIStateReputation 2: the creature regards the player at 10 or less.
                let hostile = runner.reputation(id, leader).is_some_and(|r| r <= 10);
                let seen = runner.server.state(leader).is_some_and(|s| s.perception.visible.iter().any(|e| e.id == id && e.seen()));
                PickKind::Creature { dead, corpse: dead, hostile, confused: c.data.confused != 0, seen }
            }
            Thing::Door(d) => {
                let (trap_hostile, trap_shown) = PlayInput::trap_bools(sim, id, d.faction, d.trap_flag);
                PickKind::Door { is_static: d.is_static != 0, open: d.current_open_state != tsl_sim::door::CLOSED, plot: d.object.plot != 0, locked: d.locked != 0, trap_shown, trap_hostile }
            }
            Thing::Placeable(p) => {
                let rules = &runner.server.rules;
                let row = p.appearance as i32;
                let (trap_hostile, trap_shown) = PlayInput::trap_bools(sim, id, p.faction, p.trap_flag);
                let is_room_shell = p.useable == 0
                    && p.is_static != 0
                    && (p.object.tag.eq_ignore_ascii_case(b"pr_tel_ring_rm")
                        || p.object.tag.eq_ignore_ascii_case(b"pr_261_snow")
                        || p.object.tag.eq_ignore_ascii_case(b"pr_swp_paddock")
                        || p.object.tag.eq_ignore_ascii_case(b"pr_exc_cargo_rm"));
                PickKind::Placeable {
                    // CSWSPlaceable::AddToArea: placeables.2da Hostile == 1 is.
                    hostile: int_value(rules, Table::Placeables, row, "Hostile") == Some(1),
                    disliked: runner.reputation(id, leader).is_some_and(|r| r <= 10),
                    trap_shown,
                    trap_hostile,
                    useable: p.useable != 0,
                    is_static: p.is_static != 0,
                    see_through: is_room_shell
                        || int_value(rules, Table::Placeables, row, "IgnoreStaticHitcheck").is_some_and(|v| v != 0),
                    has_inventory: p.has_inventory != 0,
                    plot: p.object.plot != 0,
                    locked: p.locked != 0,
                    corpse: p.is_corpse != 0,
                    body_bag: p.is_body_bag != 0,
                    use_search: int_value(rules, Table::Placeables, row, "UseSearch").map(|v| v != 0),
                    // The save table's f244 isn't kept in tsl-world's
                    // objects: a freshly loaded one is 0, and tsl-sim never writes it.
                    f244_zero: true,
                }
            }
            Thing::Trigger(t) if t.is_trap != 0 => {
                let (hostile, shown) = PlayInput::trap_bools(sim, id, t.faction, t.is_trap);
                if !shown {
                    return None;
                }
                if !t.points.is_empty() {
                    let sum = t.points.iter().fold(Vec3::ZERO, |acc, pt| acc + Vec3::new(f32::from_bits(pt[0]), f32::from_bits(pt[1]), f32::from_bits(pt[2])));
                    position = sum / (t.points.len() as f32);
                }
                PickKind::Trigger { trap: true, hostile }
            }
            Thing::Item(_) => PickKind::Item,
            _ => return None,
        };
        Some(PickObject { id, kind, position })
    }

    /// The 0x10 block's (hostile, trap shown) for a door or placeable (pick::trap_bools): its
    /// reputation toward the player, its faction against the player's, its TrapFlag and
    /// whether AIActionFlagMine flagged it. Not modelled: the detected-by list ( / :
    /// tsl-sim doesn't run trap detection), taken as empty.
    /// Refreshes `self.frame_objects` at most once per simulation frame using the cached
    /// `placeables.2da` lookup table so `see_all`, `passive`, `hover`, and `select_frame`
    /// never rescan all area objects or repeat 2DA string lookups 3× per frame.
    fn ensure_frame_objects(&mut self, sim: &PlaySim) {
        let key = (
            sim.runner.server.dialogue.frames,
            sim.pc,
            sim.runner.server.area_id(),
        );
        if self.frame_objects_key == key && !self.frame_objects.is_empty() {
            return;
        }
        self.frame_objects_key = key;
        self.frame_objects.clear();
        let Some(area) = sim.runner.server.area.as_ref() else { return };
        let leader = active_leader(sim);
        let rules = &sim.runner.server.rules;
        let rules_ptr = rules as *const _ as usize;
        self.frame_objects.reserve(area.list.len());
        for &oid in &area.list {
            let id = oid.0;
            if id == leader {
                continue;
            }
            let Some(thing) = area.get(oid) else { continue };
            let mut position = Vec3::from(thing.object().position());
            let kind = match thing {
                Thing::Creature(c) => {
                    let dead = (c.data.object.current_hit_points() as i32) < 1;
                    let hostile = sim.runner.reputation(id, leader).is_some_and(|r| r <= 10);
                    let seen = sim.runner.server.state(leader).is_some_and(|s| s.perception.visible.iter().any(|e| e.id == id && e.seen()));
                    PickKind::Creature { dead, corpse: dead, hostile, confused: c.data.confused != 0, seen }
                }
                Thing::Door(d) => {
                    let (trap_hostile, trap_shown) = PlayInput::trap_bools(sim, id, d.faction, d.trap_flag);
                    PickKind::Door { is_static: d.is_static != 0, open: d.current_open_state != tsl_sim::door::CLOSED, plot: d.object.plot != 0, locked: d.locked != 0, trap_shown, trap_hostile }
                }
                Thing::Placeable(p) => {
                    let row = p.appearance as i32;
                    let (hostile, row_see_through, use_search) = *self
                        .placeable_2da_cache
                        .entry((rules_ptr, row))
                        .or_insert_with(|| {
                            (
                                int_value(rules, Table::Placeables, row, "Hostile") == Some(1),
                                int_value(rules, Table::Placeables, row, "IgnoreStaticHitcheck").is_some_and(|v| v != 0),
                                int_value(rules, Table::Placeables, row, "UseSearch").map(|v| v != 0),
                            )
                        });
                    let (trap_hostile, trap_shown) = PlayInput::trap_bools(sim, id, p.faction, p.trap_flag);
                    let disliked = if hostile {
                        sim.runner.reputation(id, leader).is_some_and(|r| r <= 10)
                    } else {
                        false
                    };
                    let is_room_shell = p.useable == 0
                        && p.is_static != 0
                        && (p.object.tag.eq_ignore_ascii_case(b"pr_tel_ring_rm")
                            || p.object.tag.eq_ignore_ascii_case(b"pr_261_snow")
                            || p.object.tag.eq_ignore_ascii_case(b"pr_swp_paddock")
                            || p.object.tag.eq_ignore_ascii_case(b"pr_exc_cargo_rm"));
                    PickKind::Placeable {
                        hostile,
                        disliked,
                        trap_shown,
                        trap_hostile,
                        useable: p.useable != 0,
                        is_static: p.is_static != 0,
                        see_through: is_room_shell || row_see_through,
                        has_inventory: p.has_inventory != 0,
                        plot: p.object.plot != 0,
                        locked: p.locked != 0,
                        corpse: p.is_corpse != 0,
                        body_bag: p.is_body_bag != 0,
                        use_search,
                        f244_zero: true,
                    }
                }
                Thing::Trigger(t) if t.is_trap != 0 => {
                    let (hostile, shown) = PlayInput::trap_bools(sim, id, t.faction, t.is_trap);
                    if !shown {
                        continue;
                    }
                    if !t.points.is_empty() {
                        let sum = t.points.iter().fold(Vec3::ZERO, |acc, pt| acc + Vec3::new(f32::from_bits(pt[0]), f32::from_bits(pt[1]), f32::from_bits(pt[2])));
                        position = sum / (t.points.len() as f32);
                    }
                    PickKind::Trigger { trap: true, hostile }
                }
                Thing::Item(_) => PickKind::Item,
                _ => continue,
            };
            self.frame_objects.push(PickObject { id, kind, position });
        }
    }

    fn trap_bools(sim: &PlaySim, id: u32, faction: u32, trap_flag: u32) -> (bool, bool) {
        if trap_flag == 0 {
            return (false, false);
        }
        let runner = &sim.runner;
        let leader = active_leader(sim);
        let reputation = runner.reputation(id, leader).unwrap_or(50);
        let player_faction = runner.creature_of(leader).map(|c| c.data.stats.faction);
        let state = runner.server.state(id);
        let flagged = state.is_some_and(|s| s.trap_flagged);
        let detected = state.is_some_and(|s| {
            s.trap_found_by.contains(&leader)
                || s.trap_found_by.contains(&sim.pc)
                || runner
                    .server
                    .party
                    .creatures
                    .iter()
                    .chain(runner.server.party.client_slots.iter())
                    .any(|pm| s.trap_found_by.contains(pm))
        });
        pick::trap_bools(reputation, player_faction == Some(faction), trap_flag != 0, flagged, detected)
    }

    /// from the player's creature to every object of the passive list and the target
    /// once a frame with the scene (play_ui.rs' hover): tsl-render's sight.rs over
    /// hud_builders_sim.rs `SimSight` (the server's rooms, then the scene's rooms and Gobs with the
    /// ignore list, open doors and placeables looked past). The passive selection and Q / E read it.
    pub fn see_all(&mut self, sim: &PlaySim, scene: &Scene, play: &Play) {
        self.seen.clear();
        let Some(area) = play.world.ground(sim.runner.server.area.as_ref()).sim() else { return };
        if self.seen_module != scene.area_module {
            self.seen_module.clone_from(&scene.area_module);
            self.seen_cache.clear();
        }
        self.seen_tick = self.seen_tick.wrapping_add(1);
        let mut door_sig: u64 = 0xcbf2_9ce4_8422_2325;
        for (&did, &state) in &self.doors {
            door_sig ^= (u64::from(did) << 8) | u64::from(state);
            door_sig = door_sig.wrapping_mul(0x0100_0000_01b3);
        }
        let leader = active_leader(sim);
        self.passive(sim, play);
        let mut ids = self.list.clone();
        ids.push(self.clicks.target);
        let p_pos = play.player.pos;
        let tick = self.seen_tick;
        let target_id = self.clicks.target;
        for id in ids {
            if id == INVALID || self.seen.contains_key(&id) {
                continue;
            }
            let t_pos = sim.position(id).unwrap_or(Vec3::ZERO);
            let stagger_refresh = if id == target_id {
                tick % 2 == 0
            } else {
                (id % 6) == (tick % 6)
            };
            let seen = if !stagger_refresh
                && let Some(&(cp, ct, csig, cseen)) = self.seen_cache.get(&id)
                && csig == door_sig
                && (p_pos - cp).length_squared() < if id == target_id { 0.0225 } else { 0.25 }
                && (t_pos - ct).length_squared() < if id == target_id { 0.0225 } else { 0.25 }
            {
                cseen
            } else {
                let fresh = crate::hud_builders_sim::sees(sim, Some(scene), &area.walkmesh, (leader, p_pos), id);
                self.seen_cache.insert(id, (p_pos, t_pos, door_sig, fresh));
                fresh
            };
            self.seen.insert(id, seen);
        }
    }

    /// The object's virtual method, the height looks at it from: 1.5, a placeable's
    /// CSWCPlaceable::GetCanSeeHeight:
    /// placeables.2da CanSeeHeight of its appearance, 1.5 where the cell gives nothing.
    pub(crate) fn see_height(sim: &PlaySim, id: u32) -> f32 {
        let runner = &sim.runner;
        match runner.server.area.as_ref().and_then(|a| a.get(ObjectId(id))) {
            Some(Thing::Placeable(p)) => match tsl_world::rules::Rules::float(&runner.server.rules, Table::Placeables, p.appearance as i32, "CanSeeHeight") {
                Some((height, true)) => height,
                _ => SEE_HEIGHT,
            },
            _ => SEE_HEIGHT,
        }
    }

    /// The area's objects the passive list and the sticky mouse consider (the player aside).
    fn objects(sim: &PlaySim) -> Vec<PickObject> {
        let Some(area) = sim.runner.server.area.as_ref() else { return Vec::new() };
        let leader = active_leader(sim);
        area.list.iter().filter(|id| id.0 != leader).filter_map(|id| PlayInput::object(sim, id.0)).collect()
    }

    /// GetDefaultActions' context: the area's RestrictMode, whether the controlled leader can use
    /// Demolitions (skill 1), and the down-player chain.
    fn context(sim: &PlaySim) -> Context {
        let leader = active_leader(sim);
        let demolitions = sim.runner.can_use_skill(leader, 1);
        Context { restrict_mode: sim.runner.server.area_header.restrict_mode != 0, demolitions, player_down_aside: false }
    }

    /// Whether `id` is a non-hostile world interactable (usable placeable/computer/workbench/
    /// container, non-static closed door, non-hostile talkable creature, or disarmable mine) whose
    /// first default action is non-combat (`Use` / `OpenDoor` / `Talk` / `DisableMine`).
    pub fn is_non_hostile_interactable(sim: &PlaySim, id: u32) -> bool {
        let leader = active_leader(sim);
        if id == INVALID || id == leader {
            return false;
        }
        let Some(o) = PlayInput::object(sim, id) else { return false };
        if pick::is_hostile(&o.kind) {
            return false;
        }
        let actions = input::default_actions(&o, &PlayInput::context(sim));
        matches!(
            actions.first().map(|a| a.run),
            Some(Run::Use | Run::OpenDoor | Run::Talk | Run::DisableMine)
        )
    }

    /// Whether `target` is a lockpickable closed door or usable inventory placeable that the
    /// actively controlled PC can unlock via the Security skill (`skills[6] > 0`, `key_required == 0`).
    /// Used in Redeemed HUD mode (`hide_vanilla_hud`) where the vanilla `[Open | Security | Bash]`
    /// target action bar is hidden, so pressing `E`/`F`/`A` or single-clicking LMB smoothly unlocks
    /// and opens locked footlockers and security doors (e.g. T3-M4 in `001ebo`!).
    pub fn can_security_unlock(sim: &PlaySim, target: u32) -> bool {
        let pc = active_leader(sim);
        if target == INVALID || pc == INVALID {
            return false;
        }
        let has_security = sim
            .runner
            .creature_of(pc)
            .is_some_and(|c| c.data.stats.rules.skill_ranks.get(6).copied().unwrap_or(0) > 0);
        if !has_security {
            return false;
        }
        match sim.runner.server.area.as_ref().and_then(|a| a.get(ObjectId(target))) {
            Some(Thing::Door(d)) => {
                d.current_open_state == tsl_sim::door::CLOSED
                    && d.is_static == 0
                    && d.locked != 0
                    && d.key_required == 0
            }
            Some(Thing::Placeable(p)) => {
                p.useable != 0
                    && p.has_inventory != 0
                    && p.locked != 0
                    && p.key_required == 0
            }
            _ => false,
        }
    }

    /// The target's default actions as GetDefaultActions lists them.
    pub fn actions(sim: &PlaySim, target: u32) -> Vec<input::DefaultAction> {
        PlayInput::object(sim, target).map(|o| input::default_actions(&o, &PlayInput::context(sim))).unwrap_or_default()
    }

    /// ProcessInput's part for the mouse, once a frame: the passive list, the pick (or the
    /// sticky mouse), HandleMouseOver's cursor and UpdateStickyTarget's reticle. `gui` is a GUI
    /// control under the mouse; `busy` a conversation or the menu up (the default cursor).
    #[allow(clippy::too_many_arguments)]
    pub fn hover(&mut self, sim: &PlaySim, scene: &Scene, play: &Play, camera: &Camera, size: (u32, u32), mouse: (i32, i32), gui: bool, busy: bool) {
        let Some(area) = play.world.ground(sim.runner.server.area.as_ref()).sim() else { return };
        self.ensure_frame_objects(sim);
        let objects = std::mem::take(&mut self.frame_objects);
        let at = play.player.pos;
        let facing = Vec3::new(play.player.facing.cos(), play.player.facing.sin(), 0.0);
        self.list = pick::in_range(at, facing, &objects);
        let mut via = "";
        let leader = active_leader(sim);
        let (hovered, point) = if gui || busy || self.looking {
            (INVALID, None)
        } else {
            let (from, to) = pick::mouse_segment(camera, size, mouse.0, mouse.1);
            let object_of = |i: usize| {
                sim.object_of_instance(i)
                    .or_else(|| scene.trap_trigger_of_instance(i))
                    .filter(|&id| id != leader)
                    .and_then(|id| objects.iter().find(|o| o.id == id).cloned().or_else(|| PlayInput::object(sim, id)))
            };
            let (picked, point, steps) = pick::pick_steps(scene, &area.walkmesh, from, to, play.instance, &object_of);
            match picked {
                Some(id) => {
                    via = "the ray";
                    (id, point)
                }
                None => {
                    let (id, why) = self.sticky(sim, scene, play, camera, size, mouse, &objects);
                    if id == INVALID {
                        self.nothing_why = format!("{}; {why}", ray_said(sim, &steps));
                    } else {
                        via = "the sticky mouse";
                    }
                    (id, point)
                }
            }
        };
        self.frame_objects = objects;
        if gui || busy || self.looking {
            self.nothing_why = if gui { "a GUI control is under the mouse" } else if busy { "a conversation or the menu is up" } else { "mouse look (the right button) is on" }.to_string();
        }
        self.clicks.hovered = hovered;
        self.point = point;
        let single_hover = self.single_click_interact && !gui && !busy && PlayInput::is_non_hostile_interactable(sim, hovered);
        let cursor_target = if single_hover { hovered } else { self.clicks.target };
        let first = PlayInput::actions(sim, cursor_target).first().copied();
        self.cursor = if busy {
            input::cursor::DEFAULT
        } else {
            input::hover_cursor(hovered, cursor_target, leader, gui, self.list.contains(&hovered), first.as_ref(), self.pressed)
        };
        self.reticle = self.reticle_of(sim, scene, play, camera, size, hovered);
        if (hovered, self.cursor) != self.said {
            self.said = (hovered, self.cursor);
            let what = if hovered == INVALID { format!("nothing ({})", self.nothing_why) } else { format!("{} (by {via})", describe(sim, hovered)) };
            println!("ui: mouse over {what}: cursor {} ({:#x})", input::cursor_image(self.cursor, false), self.cursor);
        }
    }

    /// DoPassiveSelection's in-range list about the player, once a frame whether or
    /// not the mouse has been over the window (Q and E cycle it).
    pub fn passive(&mut self, sim: &PlaySim, play: &Play) {
        self.ensure_frame_objects(sim);
        let at = play.player.pos;
        let facing = Vec3::new(play.player.facing.cos(), play.player.facing.sin(), 0.0);
        self.list = pick::in_range(at, facing, &self.frame_objects);
    }

    /// The sticky mouse.
    #[allow(clippy::too_many_arguments)]
    /// The object, and when it is none why not (for the log: the passive list's objects out of sight, the
    /// nearest one's distance from the mouse against the threshold).
    fn sticky(&self, sim: &PlaySim, scene: &Scene, play: &Play, camera: &Camera, size: (u32, u32), mouse: (i32, i32), objects: &[PickObject]) -> (u32, String) {
        let Some(_) = play.world.ground(sim.runner.server.area.as_ref()).sim() else { return (INVALID, "the sticky mouse: no walkmesh".to_string()) };
        let mut unseen = Vec::new();
        let candidates: Vec<Sticky> = self
            .list
            .iter()
            .filter_map(|&id| {
                let o = objects.iter().find(|o| o.id == id)?;
                // : reuse the frame's `self.seen` (populated by `see_all`) when present
                // instead of re-casting line-of-sight rays for every object in the passive list.
                let visible = match self.seen.get(&o.id) {
                    Some(&v) => v,
                    None => {
                        let area = play.world.ground(sim.runner.server.area.as_ref()).sim()?;
                        crate::hud_builders_sim::sees(sim, Some(scene), &area.walkmesh, (active_leader(sim), play.player.pos), o.id)
                    }
                };
                if !visible {
                    unseen.push(describe(sim, id));
                    return None;
                }
                let world = sim.instance_of_object(id).and_then(|i| pick::reticle_world_of(scene, i, is_corpse(&o.kind))).unwrap_or(o.position);
                let (reticle, _) = pick::project(camera, size, world);
                // virtual method sets the 30 m range (a hostile placeable's or mine's too).
                let hostile = pick::is_hostile(&o.kind);
                Some(Sticky { id, reticle, position: o.position, hostile })
            })
            .collect();
        let threshold = pick::sticky_threshold(size.0 as i32, size.1 as i32);
        let m = Vec2::new(mouse.0 as f32, mouse.1 as f32);
        let id = pick::sticky(m, threshold, play.player.pos, camera.position, &candidates).unwrap_or(INVALID);
        if id != INVALID {
            return (id, String::new());
        }
        let nearest = candidates.iter().map(|c| (Vec3::new(c.reticle.x - m.x, c.reticle.y - m.y, c.reticle.z).length_squared(), c)).min_by(|a, b| a.0.total_cmp(&b.0));
        let mut why = format!("the sticky mouse: {} in the passive list", self.list.len());
        if !unseen.is_empty() {
            why += &format!(", out of sight {}", unseen.join(", "));
        }
        match nearest {
            Some((d2, c)) => {
                let near = pick::near_enough(play.player.pos, camera.position, c.position, c.hostile);
                why += &format!(", nearest {} at {:.0},{:.0}: {d2:.0} px squared against {threshold:.0}{}", describe(sim, c.id), c.reticle.x, c.reticle.y, if near { "" } else { ", out of range or behind the player" });
            }
            None => why += ", none in sight",
        }
        (INVALID, why)
    }

    /// UpdateStickyTarget's reticle for the object under the mouse.
    fn reticle_of(&self, sim: &PlaySim, scene: &Scene, play: &Play, camera: &Camera, size: (u32, u32), id: u32) -> Option<pick::Reticle> {
        if id == INVALID {
            return None;
        }
        let o = PlayInput::object(sim, id)?;
        let world = sim.instance_of_object(id).and_then(|i| pick::reticle_world_of(scene, i, is_corpse(&o.kind))).unwrap_or(o.position);
        // ProcessInput's range test before is set (the sticky mouse's candidates passed
        // it already; a ray-picked object beyond it has no reticle).
        if !pick::near_enough(play.player.pos, camera.position, o.position, pick::is_hostile(&o.kind)) {
            return None;
        }
        let (point, side) = pick::project(camera, size, world);
        let d = play.player.pos - o.position;
        let creature = matches!(o.kind, PickKind::Creature { .. });
        pick::reticle(point, side, size, d.dot(d), creature, pick::reticle_hostile(&o.kind))
    }

    /// The left button down over the scene.
    pub fn press(&mut self) {
        self.pressed = true;
        self.clicks.down();
    }

    /// The left button up over the scene: a selection or the
    /// target's action. `busy`: a conversation up.
    pub fn release(&mut self, sim: &mut PlaySim, busy: bool) -> Released {
        self.pressed = false;
        let released = self.clicks.up(busy);
        match released {
            Released::Selected(id) if id != INVALID => println!("ui: click selects {}", describe(sim, id)),
            Released::Selected(_) => println!("ui: click on nothing (KOTOR II has no click-to-move): {}", self.nothing_why),
            Released::Act(id) => {
                if let Some(line) = self.act(sim, id) {
                    println!("{line}");
                }
            }
            Released::Ignored => {}
        }
        released
    }

    /// Sends the Security unlock message (`6/0xc`, `AIActionUnlockObject`) for a locked door or
    /// container. On `tsl-sim`, `AIActionUnlockObject` walks into range, tries any matching key
    /// first, then rolls Security and automatically opens the door or container on success.
    /// If the lock's DC exceeds plain Security (`20 + rank`) and the party carries a Security
    /// Tunneler (`itemtype == 0x1b`, property `0x25`), applies it automatically so high-security
    /// locks (e.g. `001ebo` `cont_tunnel`) remain unlockable when the vanilla target bar is hidden.
    pub fn unlock_message(&mut self, sim: &mut PlaySim, target: u32, door: bool) -> String {
        let pc = active_leader(sim);
        let rank = sim
            .runner
            .creature_of(pc)
            .and_then(|c| c.data.stats.rules.skill_ranks.get(6).copied())
            .unwrap_or(0) as i32;
        let dc = match sim.runner.server.area.as_ref().and_then(|a| a.get(ObjectId(target))) {
            Some(Thing::Door(d)) => d.open_lock_dc as i32,
            Some(Thing::Placeable(p)) => p.open_lock_dc as i32,
            _ => 0,
        };
        let tunneler = if dc > 20 + rank {
            sim.runner
                .server
                .party
                .items
                .iter()
                .find(|it| {
                    crate::menu_data::base_int(&sim.runner, it.base_item, "itemtype") == 0x1b
                        && it.properties.iter().flatten().any(|p| p.kind == 0x25)
                })
                .map(|it| it.object.id.0)
        } else {
            None
        };
        let call = match tunneler {
            Some(item_id) => input::SecurityCall::item(target, item_id),
            None if door => input::SecurityCall::door(target),
            None => input::SecurityCall::placeable(target),
        };
        if call.clears {
            sim.runner.app_clear_all_actions(pc);
        }
        let hex: String = call.frame.iter().map(|b| format!("{b:02x}")).collect();
        let out = sim.send_input(PLAYER, pc, &call.frame);
        forward_sent_feedback(&mut sim.runner, &out.sent);
        let queued = sim.runner.server.state(pc).map_or(0, |s| s.actions.nodes.len());
        if call.holds {
            let _ = self.arm_door_hold("the door's Security");
        }
        let name = describe(sim, target);
        format!(
            "ui: security unlock on {name}: sent {hex} (6/{:#x}), the server's handler {}; {queued} actions queued on the player",
            call.frame[2],
            match &out.handled {
                Ok(h) => format!("returned {:?}", h.ret),
                Err(e) => format!("declined: {e:?}"),
            },
        )
    }

    /// The client's door message for `door` (tsl-net's `open_door`: 6/x with DOOR_OPEN, or DOOR_CLOSE for a door that is
    /// open), handed to the server's handler as the click's message is (`act`); the line to print. E's door on the
    /// server's own area (play_ui.rs `use_door_ahead`): the viewer's key, the game's message.
    pub fn door_message(&mut self, sim: &mut PlaySim, door: u32, open: bool) -> String {
        let Some(frame) = input::frame(Run::OpenDoor, door, open) else { return "the client sends nothing redemption models".to_string() };
        let hex: String = frame.iter().map(|b| format!("{b:02x}")).collect();
        let pc = crate::menu_data::party(&sim.runner).first().copied().unwrap_or(sim.pc);
        let out = sim.send_input(PLAYER, pc, &frame);
        forward_sent_feedback(&mut sim.runner, &out.sent);
        let queued = sim.runner.server.state(pc).map_or(0, |s| s.actions.nodes.len());
        format!(
            "sent {hex} (6/{:#x}), the server's handler {}; {} actions queued on the player",
            frame[2],
            match &out.handled {
                Ok(h) => format!("returned {:?}", h.ret),
                Err(e) => format!("declined: {e:?}"),
            },
            queued
        )
    }

    /// The target's first default action: the client function's
    /// message through tsl-sim's handlers. The line to print.
    pub fn act(&mut self, sim: &mut PlaySim, target: u32) -> Option<String> {
        let o = PlayInput::object(sim, target)?;
        let actions = input::default_actions(&o, &PlayInput::context(sim));
        let name = describe(sim, target);
        let Some(first) = actions.first() else { return Some(format!("ui: {name} has no default action")) };
        if first.run == Run::Talk {
            return Some(self.talk(sim, target, &name).join("\n"));
        }
        let door_open = matches!(o.kind, PickKind::Door { open: true, .. });
        if first.run == Run::Attack {
            return Some(self.default_attack(sim, target, &name).join("\n"));
        }
        let Some(frame) = input::frame(first.run, target, door_open) else {
            return Some(format!("ui: action {:?} on {name}: the client sends nothing redemption models", first.run));
        };
        let hex: String = frame.iter().map(|b| format!("{b:02x}")).collect();
        let pc = crate::menu_data::party(&sim.runner).first().copied().unwrap_or(sim.pc);
        if first.run == Run::OpenDoor {
            let dropped = sim.runner.server.state(pc).map_or(0, |s| s.actions.nodes.len());
            sim.runner.app_clear_all_actions(pc);
            println!("ui: the door's default action clears the player's actions first: {dropped} dropped");
        }
        let out = sim.send_input(PLAYER, pc, &frame);
        forward_sent_feedback(&mut sim.runner, &out.sent);
        let queued = sim.runner.server.state(pc).map_or(0, |s| s.actions.nodes.len());
        let mut line = format!(
            "ui: action {:?} on {name}: sent {hex} (6/{:#x}), the server's handler {}; {} actions queued on the player, {} unmodelled calls",
            first.run,
            frame[2],
            match &out.handled {
                Ok(h) => format!("returned {:?}", h.ret),
                Err(e) => format!("declined: {e:?}"),
            },
            queued,
            out.unmodelled.len()
        );
        if first.run == Run::OpenDoor && !door_open {
            // on a closed door (its animation 0x2726): after 6/3 with 0x2725, the
            // auto-pause's 5 s hold. On an open one (0x2742 or 0x2743) the close request has no hold.
            line += "
";
            line += &self.arm_door_hold("open");
        }
        Some(line)
    }

    fn talk(&mut self, sim: &mut PlaySim, target: u32, name: &str) -> Vec<String> {
        let party = &sim.runner.server.party;
        let first = party.client_slots.first().or(party.creatures.first()).copied();
        let player = first.and_then(|id| sim.position(id)).map(|p| p.to_array());
        let can_turn = sim.runner.creature_of(target).is_some_and(|c| c.data.not_reorienting != 0)
            && sim.runner.commandable(target)
            && !creature_disabled(sim, target);
        let i = tsl_render::hud_callbacks::TalkIn {
            gui_ready: sim.runner.server.dialogue.gui_state == 0,
            server_object: sim.runner.thing(target).is_some(),
            player,
            can_turn,
            object: target,
            position: sim.position(target).map_or([0.0; 3], |p| p.to_array()),
        };
        let effects = tsl_render::hud_callbacks::talk_callback(&i);
        if effects.is_empty() {
            return vec![format!(
                "ui: talk with {name} does nothing: {}",
                if i.gui_ready { "the target has no server object" } else { "the in-game GUI's dialog state is set" }
            )];
        }
        let mut lines = vec![format!("ui: talk with {name}")];
        let pc = crate::menu_data::party(&sim.runner).first().copied().unwrap_or(sim.pc);
        lines.extend(self.apply_effects(sim, pc, effects));
        lines
    }

    pub fn run_entry(&mut self, sim: &mut PlaySim, e: &tsl_render::action_lists::Entry, target_menu: Option<i8>) -> Vec<String> {
        use tsl_render::action_lists::Act;
        let pc = crate::menu_data::party(&sim.runner).first().copied().unwrap_or(sim.pc);
        let mut lines = Vec::new();
        let combat_before = self.combat_mode;
        let what = format!("{:?} {:#x} ({}) on {}", e.act, e.id, e.icon, describe(sim, e.target));
        let sets_combat = matches!(e.act, Act::Attack | Act::FeatAttack | Act::HostileCast | Act::Throw);
        if !combat_before {
            // : the combat round's actions removed (before the callback).
            tsl_sim::combat::with_view(&mut sim.runner, &mut tsl_sim::script::Quiet, |v| {
                use tsl_combat::Rounds;
                let r = tsl_combat::round::round_of(v, ObjectId(pc))?;
                v.round_actions_clear(r)
            });
            if !sets_combat {
                // ClearAllActions(0) after the callback, before the server reads its message.
                sim.runner.clear_all_actions(pc, false);
            }
        }
        // The callback: the
        // game's own for the plain and feat attacks, the casts, the grenades and the item uses
        // (tsl-render's hud_entry_calls.rs over hud_builders_sim.rs `SimCalls`), else the viewer's.
        let target = e.target;
        let mut frames: Vec<Vec<u8>> = Vec::new();
        // after a door callback's message (the auto-pause's hold): armed once the message is sent.
        let mut hold: Option<&'static str> = None;
        let code = crate::hud_builders_sim::code_of(e.act, false);
        if matches!(e.act, Act::Attack | Act::FeatAttack | Act::Cast | Act::HostileCast | Act::Throw | Act::UseItem) {
            let mut calls = crate::hud_builders_sim::SimCalls::new(sim, pc);
            calls.gate = Some(self.tutorial_gate.clone());
            tsl_render::hud_entry_calls::run(&mut calls, code, target, e.id, pc);
            for (row, ids) in std::mem::take(&mut calls.asks) {
                crate::tutorial_window::queue_ask(row, ids, "a target menu's callback");
            }
            let (form, combat) = (calls.form, std::mem::take(&mut calls.combat));
            lines.extend(std::mem::take(&mut calls.lines));
            frames = std::mem::take(&mut calls.frames);
            for c in combat {
                // CSWCCreature::SetCombatMode(1): the active controlled leader's is the client's.
                if c == pc {
                    self.combat_mode = true;
                } else {
                    self.member_combat.insert(c, true);
                }
            }
            if let Some(form) = form {
                let effects = tsl_render::hud_callbacks::form_select(form as i32, true);
                lines.extend(self.apply_effects(sim, target, effects));
            }
            if frames.is_empty() && form.is_none() {
                lines.push(format!("ui: {what}: the callback sent nothing"));
            }
        } else {
            match e.act {
                Act::Bash => {
                    let door = matches!(PlayInput::object(sim, target).map(|o| o.kind), Some(PickKind::Door { .. }));
                    match self.tutorial_gate.answer(BASH_TUTORIAL) {
                        Ok(()) => {
                            crate::tutorial_window::queue_ask(BASH_TUTORIAL, [pc, target, u32::from(door)], if door { "a door's bash" } else { "a placeable's bash" });
                            lines.push(format!("ui: {what}: the tutorial window takes row {BASH_TUTORIAL:#x} first: the bash waits for its answer"));
                        }
                        Err(_) => {
                            let (frame, said) = self.bash_send(sim, target, door);
                            lines.extend(said);
                            frames.push(frame);
                            if door {
                                hold = Some(BASH_HOLD);
                            }
                        }
                    }
                }
                Act::DoorSaber => {
                    lines.push(self.callback_clears_actions(sim, "the door saber's callback"));
                    frames.push(tsl_net::toserver::client::input_25(target));
                }
                Act::Implant | Act::AiScript | Act::Medical | Act::Form => {
                    let prompt = self.prompt;
                    let effects = self.callback_effects(sim, e);
                    lines.extend(self.apply_effects(sim, target, effects));
                    if self.prompt != prompt {
                        lines.push(format!("ui: use this item on whom? the prompt is {} (item {:#x}, party slot {})", if self.prompt.on { "up" } else { "down" }, self.prompt.item, self.prompt.member));
                    }
                }
                // The Security buttons ( a door's, a container's
                // a security item's: input.rs `SecurityCall`): 6/0xc, the server queues the unlock.
                Act::Security | Act::SecurityItem => {
                    let door = matches!(PlayInput::object(sim, target).map(|o| o.kind), Some(PickKind::Door { .. }));
                    let call = match (e.act, door) {
                        (Act::SecurityItem, _) => input::SecurityCall::item(target, e.id),
                        (_, true) => input::SecurityCall::door(target),
                        (_, false) => input::SecurityCall::placeable(target),
                    };
                    if call.clears {
                        let whose = if e.act == Act::SecurityItem { "the security item's callback" } else { "the door's Security callback" };
                        lines.push(self.callback_clears_actions(sim, whose));
                    }
                    if call.holds {
                        hold = Some("the door's Security");
                    }
                    frames.push(call.frame);
                }
                Act::SetMine => match sim.runner.player_can_set_mines(pc) {
                    Some(true) => match self.tutorial_gate.answer(MINE_TUTORIAL) {
                        Ok(()) => {
                            crate::tutorial_window::queue_ask(MINE_TUTORIAL, [target, e.id & 0xbfff_ffff, 0], "the mine button");
                            lines.push(format!(
                                "ui: {what}: the tutorial window takes row {MINE_TUTORIAL} first: nothing sent now, and its answer sets no mine on this target"
                            ));
                        }
                        Err(_) => {
                            let at = sim.position(target).map_or([0.0; 3], |p| p.to_array());
                            frames.push(input::use_item_frame(e.id & 0xbfff_ffff, target, at));
                        }
                    },
                    Some(false) => lines.push(format!("ui: {what}: the area takes no more mines: the engine shows the message box 0xbaf5 with no Cancel (not shown here); nothing sent")),
                    None => lines.push(format!("ui: {what}: GetPlayerCanSetMines can't be answered here: nothing sent")),
                },
                Act::DisableMine => frames.push(tsl_net::toserver::client::use_skill(1, 0, target, [0.0; 3])),
                Act::RecoverMine => frames.push(tsl_net::toserver::client::use_skill(1, 0x66, target, [0.0; 3])),
                _ => lines.push(format!("ui: {what}: its callback isn't modelled")),
            }
        }
        for frame in frames {
            let hex: String = frame.iter().map(|b| format!("{b:02x}")).collect();
            let out = sim.send_input(PLAYER, pc, &frame);
            forward_sent_feedback(&mut sim.runner, &out.sent);
            let queued = sim.runner.server.state(pc).map_or(0, |s| s.actions.nodes.len());
            lines.push(format!(
                "ui: slot runs {what}: sent {hex} (6/{:#x}), the server's handler {}; {} actions queued on the player, {} unmodelled calls",
                frame[2],
                match &out.handled {
                    Ok(h) => format!("returned {:?}", h.ret),
                    Err(e) => format!("declined: {e:?}"),
                },
                queued,
                out.unmodelled.len()
            ));
        }
        if let Some(whose) = hold {
            lines.push(self.arm_door_hold(whose));
        }
        // : a target slot out of combat mode on a hostile creature turns it on.
        if !combat_before && target_menu == Some(3) && !self.combat_mode {
            self.combat_mode = true;
        }
        if self.combat_mode != combat_before {
            lines.push("ui: combat mode on".into());
        }
        lines
    }

    pub fn tutorial_callback(&mut self, sim: &mut PlaySim, act: crate::gui_tutorial::Act) -> Vec<String> {
        use crate::gui_tutorial::Act as T;
        let pc = crate::menu_data::party(&sim.runner).first().copied().unwrap_or(sim.pc);
        let mut lines = Vec::new();
        let mut frames = Vec::new();
        let mut held = false;
        match act {
            T::UseDoor { creature: _, door } | T::UsePlaceable { creature: _, placeable: door } => {
                let is_door = matches!(act, T::UseDoor { .. });
                match self.tutorial_gate.answer(BASH_TUTORIAL) {
                    Ok(()) => {
                        crate::tutorial_window::queue_ask(BASH_TUTORIAL, [pc, door, u32::from(is_door)], "the bash again");
                    }
                    Err(_) => {
                        let (frame, said) = self.bash_send(sim, door, is_door);
                        lines.extend(said);
                        frames.push(frame);
                        held = is_door;
                    }
                }
            }
            T::Attack { attacker, target } => {
                let mut calls = crate::hud_builders_sim::SimCalls::new(sim, attacker);
                calls.gate = Some(self.tutorial_gate.clone());
                tsl_render::hud_entry_calls::run(&mut calls, crate::hud_builders_sim::code_of(tsl_render::action_lists::Act::Attack, false), target, 0, attacker);
                for (row, ids) in std::mem::take(&mut calls.asks) {
                    crate::tutorial_window::queue_ask(row, ids, "the attack again (the tutorial box's callback)");
                }
                lines.extend(std::mem::take(&mut calls.lines));
                frames = std::mem::take(&mut calls.frames);
                if !std::mem::take(&mut calls.combat).is_empty() {
                    self.combat_mode = true;
                }
            }
            T::UseItem { creature, item } => {
                let at = sim.position(creature).map_or([0.0; 3], |p| p.to_array());
                if sim.runner.creature_of(creature).is_some() {
                    frames.extend(crate::gui_tutorial::act_frame(&act, at));
                } else {
                    // Door or placeable target (e.g. planting a mine on a door after MINE_TUTORIAL, R2-50).
                    frames.push(tsl_render::input::use_item_frame(item, creature, at));
                }
            }
            T::FeatAttack { creature, .. } | T::Cast { creature, .. } => {
                let at = sim.position(creature).map_or([0.0; 3], |p| p.to_array());
                frames.extend(crate::gui_tutorial::act_frame(&act, at));
            }
            T::Grenade { user, word, target } => {
                let mut calls = crate::hud_builders_sim::SimCalls::new(sim, pc);
                tsl_render::hud_entry_calls::throw_send(&mut calls, user, word, target);
                lines.extend(std::mem::take(&mut calls.lines));
                frames = std::mem::take(&mut calls.frames);
                if !std::mem::take(&mut calls.combat).is_empty() {
                    self.combat_mode = true;
                }
            }
            T::RemoveLastAction => {
                if let Some(Thing::Creature(c)) = sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(pc)))
                    && c.data.combat_round.drop_last_action()
                {
                    lines.push("ui: tutorial window: dropped the last combat-round action".to_string());
                } else {
                    sim.runner.app_clear_all_actions(pc);
                    lines.push("ui: tutorial window: cleared queued actions".to_string());
                }
            }
            other => lines.push(format!("ui: tutorial window: the callback's {other:?} is not carried out by the viewer")),
        }
        // The bash the box's answer runs is the slot's own bash, run again:
        // its line is the slot's, with the object's name, so a drive's proof of a bash reads the same line whether
        // the window came first or not.
        let bash_of = match act {
            T::UseDoor { door, .. } | T::UsePlaceable { placeable: door, .. } => Some(describe(sim, door)),
            _ => None,
        };
        for frame in frames {
            let out = sim.send_input(PLAYER, pc, &frame);
            forward_sent_feedback(&mut sim.runner, &out.sent);
            let handled = match &out.handled {
                Ok(h) => format!("returned {:?}", h.ret),
                Err(e) => format!("declined: {e:?}"),
            };
            let word = frame.get(2).copied().unwrap_or(0);
            lines.push(match &bash_of {
                Some(on) => format!("ui: slot runs Bash on {on} again, as the tutorial window's answer: sent 6/{word:#x}, the server's handler {handled}"),
                None => format!("ui: tutorial window: the callback's {act:?} sends 6/{word:#x}, the server's handler {handled}"),
            });
        }
        if held {
            lines.push(self.arm_door_hold(BASH_HOLD));
        }
        lines
    }

    fn callback_clears_actions(&mut self, sim: &mut PlaySim, whose: &str) -> String {
        let pc = crate::menu_data::party(&sim.runner).first().copied().unwrap_or(sim.pc);
        let dropped = sim.runner.server.state(pc).map_or(0, |s| s.actions.nodes.len());
        let round = sim.runner.creature_of(pc).map_or(0, |c| c.data.combat_round.actions.len());
        sim.runner.app_clear_all_actions(pc);
        format!("ui: {whose} clears the player's actions: {dropped} queued and {round} combat round actions dropped")
    }

    fn arm_door_hold(&mut self, whose: &str) -> String {
        // test: the hold is set when <= 0 (a NaN fails it, as the x87 compare does).
        let free = self.auto_paused.delay <= 0.0;
        let waiting = !free;
        self.auto_paused.arm_hold();
        if waiting {
            format!("ui: {whose}: the auto-pause's hold is not armed: a pause waits (delay={:.3})", self.auto_paused.delay)
        } else {
            format!("ui: {whose}: the auto-pause's 5 s hold armed")
        }
    }

    fn bash_send(&mut self, sim: &mut PlaySim, target: u32, door: bool) -> (Vec<u8>, Vec<String>) {
        let mut lines = Vec::new();
        if door {
            lines.push(self.callback_clears_actions(sim, "the door's bash"));
        }
        (input::attack_frame(target, 0), lines)
    }

    fn default_attack(&mut self, sim: &mut PlaySim, target: u32, name: &str) -> Vec<String> {
        let pc = crate::menu_data::party(&sim.runner).first().copied().unwrap_or(sim.pc);
        let mut calls = crate::hud_builders_sim::SimCalls::new(sim, pc);
        calls.gate = Some(self.tutorial_gate.clone());
        tsl_render::hud_entry_calls::run(&mut calls, crate::hud_builders_sim::code_of(tsl_render::action_lists::Act::Attack, false), target, tsl_render::target_lists::ATTACK, pc);
        for (row, ids) in std::mem::take(&mut calls.asks) {
            crate::tutorial_window::queue_ask(row, ids, "a creature's default attack");
        }
        let mut lines = std::mem::take(&mut calls.lines);
        let frames = std::mem::take(&mut calls.frames);
        let combat = std::mem::take(&mut calls.combat);
        for c in combat {
            // CSWCCreature::SetCombatMode(1): the active controlled leader's is the client's.
            if c == pc {
                if !self.combat_mode {
                    lines.push(format!("ui: attack on {name}: combat mode on"));
                }
                self.combat_mode = true;
            } else {
                self.member_combat.insert(c, true);
            }
        }
        if frames.is_empty() {
            lines.push(format!("ui: action Attack on {name}: sent nothing (the tutorial window took its ask)"));
        }
        for frame in frames {
            let hex: String = frame.iter().map(|b| format!("{b:02x}")).collect();
            let out = sim.send_input(PLAYER, pc, &frame);
            forward_sent_feedback(&mut sim.runner, &out.sent);
            let queued = sim.runner.server.state(pc).map_or(0, |s| s.actions.nodes.len());
            lines.push(format!(
                "ui: action Attack on {name}: sent {hex} (6/{:#x}), the server's handler {}; {} actions queued on the player, {} unmodelled calls",
                frame[2],
                match &out.handled {
                    Ok(h) => format!("returned {:?}", h.ret),
                    Err(e) => format!("declined: {e:?}"),
                },
                queued,
                out.unmodelled.len()
            ));
        }
        lines
    }

    /// R (0xef): the target's first default action.
    pub fn default_action(&mut self, sim: &mut PlaySim) {
        let target = self.clicks.target;
        if target == INVALID {
            println!("ui: R: no target");
            return;
        }
        if let Some(line) = self.act(sim, target) {
            println!("{line}");
        }
    }

    /// Q/E (0xcc/0xcd): Q the passive list's entry
    /// after the target, E the one before, skipping (and dropping) what the player can't see
    /// in combat mode only hostile creatures. `e` is E (SelectNext).
    pub fn select(&mut self, sim: &PlaySim, play: &Play, e: bool) -> input::Cycled {
        let key = if e { "E (SelectNext)" } else { "Q (SelectPrev)" };
        let objects = PlayInput::objects(sim);
        let kind = |id: u32| objects.iter().find(|o| o.id == id).map(|o| (matches!(o.kind, PickKind::Creature { .. }), pick::is_hostile(&o.kind)));
        let seen = &self.seen;
        let mut sight = |id: u32| objects.iter().any(|o| o.id == id) && sight_of(seen, sim, play, id);
        let filter = if self.combat_mode { 2 } else { 0 };
        let cycled = input::cycle(&mut self.list, self.clicks.target, e, filter, &kind, &mut sight);
        match cycled {
            input::Cycled::Selected(id) => {
                self.clicks.target = id;
                println!("ui: {key} selects {}", describe(sim, id));
            }
            input::Cycled::Cleared => {
                self.clicks.target = INVALID;
                println!("ui: {key}: nothing in sight, no target");
            }
            input::Cycled::Unchanged => println!("ui: {key}: nothing to select"),
        }
        cycled
    }

    /// ProcessInput's drop of the target after 0.5 s of driving (input::drive_drops_target):
    /// `speed` the drive's GetCurSpeed. The auto-pause's delay isn't modelled (0).
    /// True when the target drops (the caller clears the HUD's).
    pub fn drive_tick(&mut self, speed: f32, dt: f32) -> bool {
        if input::drive_drops_target(&mut self.drive_timer, self.combat_mode, self.auto_paused.delay, self.clicks.target, speed, dt) {
            self.clicks.target = INVALID;
            println!("ui: driving 0.5 s drops the target");
            return true;
        }
        false
    }

    /// SetAutoPaused(1, reason) with the viewer's pause as GetPausedByCombat and the other
    /// pause: Some(reason) when it paused (SetPausedByCombat(1, reason, 0)).
    pub fn auto_pause(&mut self, reason: u8, name: &str, paused: bool) -> Option<u8> {
        let call = self.auto_paused.set(true, reason, paused, paused);
        let what = match call {
            Some(input::PauseCall::Pause(_)) => "pauses",
            _ if self.auto_paused.waiting() && self.auto_paused.reason == reason => "waits 1 s",
            _ if paused => "nothing: already paused",
            _ => "nothing: already auto-paused",
        };
        println!("ui: autopause (reason {reason}: {name}): {what}");
        matches!(call, Some(input::PauseCall::Pause(_))).then_some(reason)
    }

    /// MainLoop's SetAutoPaused steps each frame: the pause key's SetAutoPaused(0, 0) when the
    /// viewer was unpaused with the bit set (GetAutoPaused: cases 0xe0, 0xfd and
    /// 0xf1), then the block (input::AutoPaused::tick). Some(reason) when a delayed pause
    /// paused.
    pub fn auto_pause_frame(&mut self, paused: bool, dt: f32) -> Option<u8> {
        if self.was_paused && !paused && self.auto_paused.on {
            self.auto_paused.set(false, 0, false, false);
        }
        self.was_paused = paused;
        let calls = self.auto_paused.tick(dt, self.combat_mode, paused, paused);
        calls.into_iter().find_map(|c| match c {
            input::PauseCall::Pause(reason) => {
                println!("ui: autopause (reason {reason}: the delayed pause, MainLoop)");
                Some(reason)
            }
            input::PauseCall::Unpause => None,
        })
    }

    /// Before the simulation's frame: where --play's player is (PlaySim::sync_player put it).
    pub fn synced(&mut self, at: Vec3, facing: f32) {
        self.synced = Some((at, facing));
    }

    /// After the simulation's frame: when an action or script moved or turned the player's creature,
    /// --play shows the server's position/facing this frame (motion.rs `server_move`).
    pub fn follow_server(&mut self, sim: &PlaySim, play: &mut Play) {
        let Some((synced_pos, synced_facing)) = self.synced.take() else { return };
        let pc = sim.pc;
        let Some(c) = sim.runner.creature_of(pc) else { return };
        let at = Vec3::from(c.data.object.position());
        let o = c.data.object.orientation();
        let facing = if o[0] == 0.0 && o[1] == 0.0 { play.player.facing } else { o[1].atan2(o[0]) };
        let teleported = (at - synced_pos).truncate().length() > 1.5
            || (at.z - synced_pos.z).abs() > 1.5
            || (at - play.player.pos).truncate().length() > 1.5
            || (at.z - play.player.pos.z).abs() > 1.5;
        let moved = at.distance(synced_pos) > 1e-4;
        let state = sim.runner.server.state(pc);
        let angle_diff = (facing - synced_facing + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        let turned = angle_diff.abs() > 1e-4;
        // Keep the player in server-driven mode across sub-tick/planning frames of MoveToPoint / OpenDoor / UseObject
        // so high-FPS frames where `at == synced` do not fall back to `drive_pick(0.0)` and freeze walking in PAUSE.
        let server_walking = state.is_some_and(|s| s.actions.has(1) || (!s.actions.nodes.is_empty() && matches!(s.motion.movement_state, 0 | 2)));
        if teleported || moved || turned || server_walking {
            // A server teleport (> 1.5 m jump, e.g. Dueling Ring entry/exit or Polar Vision warp) MUST
            // ALWAYS bypass any active client click/goto route so the teleport is never dropped and
            // overwritten back inside the room on the next `sync_player` frame!
            if teleported {
                play.route = None;
                play.route_detour = None;
                self.route_held = false;
            } else if play.route.as_ref().is_some_and(|r| !r.points.is_empty()) {
                if !self.route_held {
                    self.route_held = true;
                    let queue: Vec<String> = sim.runner.server.state(pc).map(|s| s.actions.nodes.iter().map(|n| format!("{:#x}", n.kind)).collect()).unwrap_or_default();
                    println!("ui: the server moved the player's creature (its queue {queue:?}) but the route the player is walking (G, a drive's goto) holds it: the move is not shown and the next frame puts the creature back");
                }
                return;
            }
            self.route_held = false;
            let running = !teleported && sim.runner.server.state(pc).is_some_and(|s| s.motion.running);
            play.motion.server_move = Some((at, facing, running));
        }
    }

    #[allow(clippy::neg_cmp_op_on_partial_ord)] // the hold as the engine tests it: a NaN is not above 0
    pub fn drive_hold(&mut self, sim: &mut PlaySim, axes: (f32, f32), dt: f32) -> (f32, f32) {
        let pc = sim.pc;
        let blocked = sim.runner.server.state(pc).is_some_and(|s| !s.actions.nodes.is_empty());
        let commandable = sim.runner.commandable(pc);
        // The control's speed: how far the drive is pushed.
        let speed = (axes.0 * axes.0 + axes.1 * axes.1).sqrt().min(1.0);
        let was = self.drive_hold;
        if axes == (0.0, 0.0) {
            self.drive_hold_said = 0;
        }
        match input::drive_hold(&mut self.drive_hold, blocked, axes, dt, commandable, speed) {
            input::DriveHold::Held => {
                if !(was > 0.0) && self.drive_hold_said & 1 == 0 {
                    self.drive_hold_said |= 1;
                    println!("ui: the drive keys wait 0.3 s before they take over from the player's {} queued actions", sim.runner.server.state(pc).map_or(0, |s| s.actions.nodes.len()));
                }
                (0.0, 0.0)
            }
            input::DriveHold::Clear => {
                sim.runner.app_clear_all_actions(pc);
                println!("ui: the drive keys, held 0.3 s, clear the player's actions");
                axes
            }
            input::DriveHold::Again => axes,
            input::DriveHold::Free => {
                if blocked && was > 0.0 && !commandable && self.drive_hold_said & 2 == 0 {
                    self.drive_hold_said |= 2;
                    println!("ui: the drive keys clear nothing: the player's creature takes no commands");
                }
                axes
            }
        }
    }

    /// The simulation's doors that opened or closed since the last frame open or close in
    /// --play's walking world (its door at the same place), and the placeables and doors the simulation no longer has
    /// leave it: `--client match`'s copy of the area only (under `--client messages` the walk is on the server's own
    /// area, `World::Server`, and there is nothing to mirror).
    pub fn mirror_doors(&mut self, sim: &PlaySim, play: &mut Play) {
        let Some(area) = sim.runner.server.area.as_ref() else { return };
        // Ids repeat from module to module: what was mirrored is the module left behind's.
        let first = self.mirrored_module != sim.runner.server.module.name;
        if first {
            self.mirrored_module = sim.runner.server.module.name.clone();
            self.doors.clear();
            self.placeables.clear();
            self.door_at.clear();
        }
        if play.world.is_server() {
            // The walk is on the server's own area: a door the server opened or closed is opened or closed for the walker
            // at once, with no copy to bring into step. The line says so when it changes, as the copy's mirror did.
            for &id in &area.list {
                let Some(Thing::Door(d)) = area.get(id) else { continue };
                let state = d.open_state;
                if self.doors.insert(id.0, state).is_some_and(|was| was != state) {
                    println!("ui: door {} {} in the walking world (the server's own area: nothing is mirrored)", String::from_utf8_lossy(&d.object.tag), if state == tsl_sim::door::CLOSED { "closed" } else { "opened" });
                }
            }
            return;
        }
        let World::Sim(walk) = &mut play.world else { return };
        let of_kind = |placeable: bool| -> HashMap<u32, Vec3> {
            area.list
                .iter()
                .filter_map(|&id| match area.get(id) {
                    Some(Thing::Placeable(p)) if placeable => Some((id.0, Vec3::from(p.object.position()))),
                    Some(Thing::Door(d)) if !placeable => Some((id.0, Vec3::from(d.object.position()))),
                    _ => None,
                })
                .collect()
        };
        let (placeables_now, doors_now) = (of_kind(true), of_kind(false));
        // The walking world's copies to take out, and why: the objects the simulation destroyed since the last frame
        // (CSWSPlaceable::RemoveFromArea and CSWSDoor::RemoveFromArea take the object out of the area
        // with its static bounding box, RemoveStaticBoundingBox ), found by kind and place.
        let mut gone: Vec<(ObjectId, String)> = Vec::new();
        let copy_at = |walk: &tsl_render::area::SimArea, placeable: bool, at: Vec3| {
            walk.list.iter().copied().find(|w| match walk.objects.get(w) {
                Some(Thing::Placeable(x)) => placeable && Vec3::from(x.object.position()).distance(at) < 0.01,
                Some(Thing::Door(x)) => !placeable && Vec3::from(x.object.position()).distance(at) < 0.01,
                _ => false,
            })
        };
        for (placeable, before, now) in [(true, std::mem::replace(&mut self.placeables, placeables_now.clone()), &placeables_now), (false, std::mem::replace(&mut self.door_at, doors_now.clone()), &doors_now)] {
            for (id, at) in before {
                if !now.contains_key(&id)
                    && let Some(w) = copy_at(walk, placeable, at)
                {
                    gone.push((w, format!("the simulation destroyed {id:#x}")));
                }
            }
        }
        // The first frame in a module: the walking world of a module entered again is built from the module's templates,
        // while the simulation's area comes back as it was left (GAMEINPROGRESS), so a placeable or door destroyed on an
        // earlier visit (an opened door's invisible blocker, a bashed crate) is in the copy alone: every copy with no
        // simulation object of its kind at its place goes (on a first visit the two areas come from the same .git and
        // nothing is taken).
        if first {
            let copies: Vec<(ObjectId, bool, Vec3)> = walk
                .list
                .iter()
                .filter_map(|&w| match walk.objects.get(&w) {
                    Some(Thing::Placeable(x)) => Some((w, true, Vec3::from(x.object.position()))),
                    Some(Thing::Door(x)) => Some((w, false, Vec3::from(x.object.position()))),
                    _ => None,
                })
                .collect();
            for w in copies_without_a_server_object(&copies, &placeables_now, &doors_now) {
                if !gone.iter().any(|(g, _)| *g == w) {
                    gone.push((w, "the simulation's area has none there (destroyed on an earlier visit)".to_string()));
                }
            }
        }
        for (w, why) in gone {
            let (kind, tag) = match walk.objects.get(&w) {
                Some(Thing::Door(d)) => ("door", String::from_utf8_lossy(&d.object.tag).into_owned()),
                Some(t) => ("placeable", String::from_utf8_lossy(&t.object().tag).into_owned()),
                None => continue,
            };
            walk.remove_static_box(w);
            walk.walkmeshes.remove(&w);
            walk.door_outlines.remove(&w);
            walk.objects.remove(&w);
            walk.list.retain(|&o| o != w);
            println!("ui: {kind} {tag} (the walking world's {:#x}) taken out of the walking world with its static box and walkmesh: {why}", w.0);
        }
        for &id in &area.list {
            let Some(Thing::Door(d)) = area.get(id) else { continue };
            // Mirror the committed walkmesh state (`open_state`), not `current_open_state`, so the walking
            // world stays closed until the door's opening animation reaches its commit deadline.
            let state = d.open_state;
            let was = self.doors.insert(id.0, state);
            let at = Vec3::from(d.object.position());
            let mine = walk.list.iter().copied().find(|w| matches!(walk.objects.get(w), Some(Thing::Door(x)) if Vec3::from(x.object.position()).distance(at) < 0.01));
            let walking = mine.and_then(|w| match walk.objects.get(&w) {
                Some(Thing::Door(x)) => Some(x.current_open_state),
                _ => None,
            });
            if !door_to_mirror(was, state, walking) {
                continue;
            }
            if let Some(w) = mine
                && let Some(Thing::Door(x)) = walk.objects.get_mut(&w)
            {
                // The lock goes with it: the walking world's copy of a module visited before is its template's.
                x.locked = d.locked;
                x.set_open_state(state, true);
                walk.commit_door(w);
                println!("ui: door {} {} in the walking world", String::from_utf8_lossy(&d.object.tag), if state == tsl_sim::door::CLOSED { "closed" } else { "opened" });
            }
        }
    }

    /// The cursor's image (SetSoftwareMouseCursor's name for it: `cursor` already holds the
    /// down one while the button is held, as HandleMouseOver asked for it).
    pub fn cursor_image(&self) -> &'static str {
        input::cursor_image(self.cursor, self.pressed)
    }
}

/// An object as the log names it: its name, tag and id.
pub fn describe(sim: &PlaySim, id: u32) -> String {
    let Some(t) = sim.runner.server.area.as_ref().and_then(|a| a.get(ObjectId(id))) else { return format!("{id:#x}") };
    let tag = String::from_utf8_lossy(&t.object().tag).into_owned();
    let kind = match t {
        Thing::Creature(_) => "creature",
        Thing::Door(_) => "door",
        Thing::Placeable(_) => "placeable",
        Thing::Item(_) => "item",
        Thing::Trigger(_) => "trigger",
        _ => "object",
    };
    format!("{kind} {tag} ({id:#x})")
}

/// What the mouse's ray tests met, for the log: a room's walkmesh, a Gob that is no object, an object step 3
/// does not pick, or nothing.
fn ray_said(sim: &PlaySim, steps: &[pick::Step]) -> String {
    let said: Vec<String> = steps
        .iter()
        .map(|s| match *s {
            pick::Step::Nothing => "the ray met nothing".to_string(),
            pick::Step::Room(p) => format!("the ray met a room's walkmesh at {:.2},{:.2},{:.2}", p.x, p.y, p.z),
            pick::Step::Gob { instance, point, object: None, .. } => format!("the ray met scene instance {instance}, no object of the area, at {:.2},{:.2},{:.2}", point.x, point.y, point.z),
            pick::Step::Gob { object: Some(id), rule, .. } => {
                let why = match rule {
                    Some(pick::Rule::Nothing) => "not picked (step 3: not useable, static, open or a corpse)",
                    Some(pick::Rule::LookThrough) => "looked through (IgnoreStaticHitcheck)",
                    _ => "picked",
                };
                format!("the ray met {}: {why}", describe(sim, id))
            }
        })
        .collect();
    said.join(", then ")
}

/// A placeable's IsCorpse, which sends CSWCPlaceable::GetReticlePoint to its "rootdummy".
fn is_corpse(kind: &PickKind) -> bool {
    matches!(kind, PickKind::Placeable { corpse: true, .. })
}

/// The walking world's copies (id, placeable or door, where) with no simulation object of their kind within 0.01 m
/// (the first frame of a module: the copy was built from the templates, the simulation's area kept what the player did
/// on an earlier visit).
fn copies_without_a_server_object(copies: &[(ObjectId, bool, Vec3)], placeables: &HashMap<u32, Vec3>, doors: &HashMap<u32, Vec3>) -> Vec<ObjectId> {
    copies
        .iter()
        .filter(|(_, placeable, at)| !(if *placeable { placeables } else { doors }).values().any(|p| p.distance(*at) < 0.01))
        .map(|(w, _, _)| *w)
        .collect()
}

/// Whether a simulation door's state `state` is mirrored into the walking world this frame: when it changed since the
/// last frame (`was`), and, the first time a door is seen in a module (`was` None: just after a module change), when
/// the walking world's copy (`walking`) holds another state. The walking world of a module entered again is built from
/// the module's templates (its doors closed, some locked), while the simulation's area comes back from
/// GAMEINPROGRESS as it was left: the prologue's doors the player had opened stood open on the screen and in the
/// simulation but stayed closed to the viewer's walker after the hull, so a goto and the walk keys stopped at them.
fn door_to_mirror(was: Option<u8>, state: u8, walking: Option<u8>) -> bool {
    match was {
        Some(w) => w != state,
        None => walking.is_some_and(|w| w != state),
    }
}

/// Forwards server-side `SendFeedbackMessage` replies emitted by `Runner::handle_client_frame`
/// (e.g. untrained-skill refusals on Security/Demolitions) into the party's feedback queue so
/// `feedback_play::Session::take` displays them in the Feedback Log and target popups.
fn forward_sent_feedback(runner: &mut tsl_sim::script::Runner, sent: &[tsl_net::toserver::Call]) {
    for call in sent {
        if let tsl_net::toserver::Call::Feedback { creature, kind, ids } = call {
            let object = ids.as_ref().and_then(|v| v.first().copied());
            runner.server.party.calls.push(tsl_sim::party_world::Call::ObjectFeedback {
                creature: *creature,
                message: *kind,
                object,
            });
        }
    }
}

/// True when a creature is dead, debilitated, or locked in a deactivated/disabled looping animation
/// (`DEACTIVATE` 0x2786, `SLEEP` 0x2785, `STUN` 0x2791, `HORROR` 0x2792, `DEAD` 0x2716/0x2718/0x27ac)
/// and must neither wake into talk poses nor rotate toward speakers.
pub(crate) fn creature_disabled(sim: &PlaySim, id: u32) -> bool {
    let disabled_anim = |a: u32| matches!(a, 0x2785 | 0x2786 | 0x2791 | 0x2792 | 0x279b | 0x2716 | 0x2718 | 0x27ac);
    let Some(c) = sim.runner.creature_of(id) else { return false };
    if sim.runner.get_dead(id) || tsl_sim::creature_stats::debilitated(&sim.runner, id, false).unwrap_or(false) {
        return true;
    }
    if disabled_anim(c.data.object.animation) {
        return true;
    }
    sim.runner.server.state(id).is_some_and(|s| disabled_anim(s.motion.animation))
}

#[cfg(test)]
mod tests {
    use super::{HashMap, ObjectId, Vec3, copies_without_a_server_object, door_to_mirror};
    use tsl_render::overlay::Overlay;

    /// A module entered again: the walking world's template copy has a blocker placeable and a door the simulation
    /// destroyed on the earlier visit, and a crate and a door it kept; only the two the simulation no longer has go, each
    /// matched by its own kind (a door at a placeable's place does not keep it).
    #[test]
    fn the_copies_the_simulation_destroyed_on_an_earlier_visit_go() {
        let copies = [
            (ObjectId(1), true, Vec3::new(1.0, 2.0, 0.0)),
            (ObjectId(2), true, Vec3::new(5.0, 5.0, 0.0)),
            (ObjectId(3), false, Vec3::new(9.0, 0.0, 0.0)),
            (ObjectId(4), false, Vec3::new(1.0, 2.0, 0.0)),
        ];
        let placeables = HashMap::from([(0x40, Vec3::new(5.0, 5.0, 0.0))]);
        let doors = HashMap::from([(0x41, Vec3::new(9.0, 0.0, 0.0))]);
        assert_eq!(copies_without_a_server_object(&copies, &placeables, &doors), vec![ObjectId(1), ObjectId(4)]);
        // Both areas from the same .git (a first visit): nothing goes.
        let placeables = HashMap::from([(1, Vec3::new(1.0, 2.0, 0.0)), (2, Vec3::new(5.0, 5.0, 0.0))]);
        let doors = HashMap::from([(3, Vec3::new(9.0, 0.0, 0.0)), (4, Vec3::new(1.0, 2.0, 0.0))]);
        assert!(copies_without_a_server_object(&copies, &placeables, &doors).is_empty());
    }
    use tsl_sim::door::{CLOSED, OPEN_FRONT};

    /// A door first seen after a module change is mirrored when the walking world's copy differs (a module entered
    /// again: the walking world's template door closed, the simulation's open), and not when the two agree; after
    /// that, a door is mirrored when the simulation's state changes.
    #[test]
    fn a_door_first_seen_is_mirrored_when_the_walking_world_differs() {
        assert!(door_to_mirror(None, OPEN_FRONT, Some(CLOSED)));
        assert!(!door_to_mirror(None, CLOSED, Some(CLOSED)));
        assert!(!door_to_mirror(None, OPEN_FRONT, None));
        assert!(door_to_mirror(Some(CLOSED), OPEN_FRONT, Some(CLOSED)));
        assert!(!door_to_mirror(Some(OPEN_FRONT), OPEN_FRONT, Some(CLOSED)));
    }

    /// Round 10 `#419` adversarial end-to-end `207tel` Telos Dueling Ring exit + room-shell test:
    /// 1. Proves `pr_tel_ring_room` does NOT occlude `hud_builders_sim::sees` (`gobs_hit`) or
    ///    mouse raycast (`pick::pick_steps`) onto `pr_tel_ring_ex` inside the Octagonal Cage!
    /// 2. Proves `use_door_ahead` on `pr_tel_ring_ex` teleports BOTH `play.player.pos` AND server Exile
    ///    cleanly back to `TEL_CANTINA_RETURN` (`[28.5, -22.3, 10.20]`) EVEN WHILE the player holds
    ///    `input = Vec2::new(0.0, -1.0)` AND has an active `play.route = Some(...)`!
    /// End-to-end proof for the flush, normal-opening, bidirectional `207tel` Dueling Ring door
    /// (`pr_tel_ring_dr` / retail `DOR_TEL14`) and stitched cross-room walkmesh:
    /// 1. Zero legacy static teleport placeables (`pr_tel_ring_en` / `pr_tel_ring_ex`) exist;
    ///    `pr_tel_ring_dr` is a real animated `Thing::Door` bound in `PlaySim::doors`.
    /// 2. `pr_tel_ring_room` NEVER blocks LOS (`sees`) or mouse picking (`pick_steps`) to
    ///    `pr_tel_ring_dr` from EITHER the Cantina side OR the Ring side.
    /// 3. Closed `pr_tel_ring_dr` physically blocks `W` walk-through; pressing `E` (`use_door_ahead`)
    ///    opens `pr_tel_ring_dr` cleanly from the Cantina side so holding `W` literally walks
    ///    straight through the open doorway into the Octagon Ring; closing & re-opening via `E`
    ///    from the Ring side works symmetrically so holding `W` south literally walks straight back
    ///    out into the Cantina Swoop Lounge with zero teleport jank!
    /// 4. Jax Vorn's dialogue exit script (`S_UFC_RING_RET`) STILL snaps both client & server Exile
    ///    back to `TEL_CANTINA_RETURN` even with stick drift held.
    #[test]
    fn round10_207tel_ring_exit_succeeds_with_held_input_active_route_and_room_shell_transparent() {
        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let mut res = tsl_render::resources::Resources::new(
            &game,
            Some("207tel"),
            tsl_render::resources::DEFAULT_TEXTURE_PACK,
        )
        .expect("207tel res");
        let mut area = tsl_render::area::Area::load(&mut res, "207tel", true).expect("207tel area");
        let spot = area.entry.expect("207tel entry");
        let spawn = crate::stand_in(&mut res, &mut area, spot, true);
        let mut scene = tsl_render::scene::Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play");
        play.driving = true;
        let mut ui = crate::play_ui::PlayUi::new(&game, None, "207tel", &scene, &play, None, (1280, 720), 56.0)
            .expect("207tel PlayUi");
        ui.sim.pack_mounted = true;
        ui.sim.runner.server.classic_vanilla_only = false;
        ui.sim.bootstrap_redeemed_party(&mut scene, play.player.pos, play.player.facing);
        ui.sim.ensure_phase_a();
        let _ = ui.sim.sync_area_placeables(&mut scene);

        // Find real `pr_tel_ring_dr` Door & `pr_tel_ann` in `207tel` server area; verify ZERO legacy placeable doors.
        let (door_id, door_pos, ann_id, has_room_shell) = {
            let sarea = ui.sim.runner.server.area.as_ref().expect("207tel server area");
            let mut dr = None;
            let mut ann = None;
            let mut shell = false;
            for id in &sarea.list {
                match sarea.objects.get(id) {
                    Some(tsl_sim::Thing::Door(d)) if d.object.tag.eq_ignore_ascii_case(tsl_sim::phase_a::TAG_TEL_RING_DOOR) => {
                        dr = Some((id.0, Vec3::from(d.object.position())));
                    }
                    Some(tsl_sim::Thing::Placeable(p))
                        if p.object.tag.eq_ignore_ascii_case(tsl_sim::phase_a::TAG_TEL_RING_ENTRY)
                            || p.object.tag.eq_ignore_ascii_case(tsl_sim::phase_a::TAG_TEL_RING_EXIT) =>
                    {
                        panic!("Legacy static teleport placeable {:?} must NOT exist in 207tel!", String::from_utf8_lossy(&p.object.tag));
                    }
                    Some(tsl_sim::Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(b"pr_tel_ring_rm") => {
                        shell = true;
                    }
                    Some(tsl_sim::Thing::Creature(c)) if c.data.object.tag.eq_ignore_ascii_case(tsl_sim::phase_a::TAG_TEL_ANN) => {
                        ann = Some(id.0);
                    }
                    _ => {}
                }
            }
            let (did, dpos) = dr.expect("real DOR_TEL14 door pr_tel_ring_dr must exist in 207tel");
            (did, dpos, ann.expect("pr_tel_ann must exist in 207tel"), shell)
        };
        assert!(has_room_shell, "pr_tel_ring_rm room shell must exist in 207tel");
        assert!(
            ui.sim.instance_of_object(door_id).is_some(),
            "pr_tel_ring_dr ({door_id:#x}) MUST be bound to a Scene door instance in PlaySim::doors!"
        );
        assert!(
            scene.instances.iter().any(tsl_render::pick::is_room_shell_placeable),
            "pr_tel_ring_room must be materialized and identified as a transparent room-shell placeable"
        );

        let dt = 1.0 / 30.0;
        let _ = ui.frame(dt, &mut scene, Some(&mut play), false);
        play.frame(&mut scene, glam::Vec2::ZERO, false, dt, true, ui.sim.runner.server.area.as_ref());

        // 1. Verify `pr_tel_ring_room` NEVER blocks LOS (`sees`) OR mouse pick (`pick_steps`)
        //    to `pr_tel_ring_dr` from EITHER the Cantina side OR the Ring side!
        for (side_label, eye_pos, ray_from, ray_to) in [
            (
                "Cantina side",
                Vec3::new(door_pos.x, door_pos.y - 1.60, door_pos.z),
                door_pos + Vec3::new(0.0, -2.0, 1.4),
                door_pos + Vec3::new(0.0, 0.5, 1.2),
            ),
            (
                "Ring side",
                Vec3::new(door_pos.x, door_pos.y + 1.80, door_pos.z),
                door_pos + Vec3::new(0.0, 2.2, 1.4),
                door_pos + Vec3::new(0.0, -0.5, 1.2),
            ),
        ] {
            let sarea = ui.sim.runner.server.area.as_ref().unwrap();
            assert!(
                crate::hud_builders_sim::sees(&ui.sim, Some(&scene), &sarea.walkmesh, (ui.sim.pc, eye_pos), door_id),
                "{side_label}: LOS to pr_tel_ring_dr MUST NOT be blocked by pr_tel_ring_room!"
            );
            let leader = crate::play_input::active_leader(&ui.sim);
            let object_of = |i: usize| {
                ui.sim
                    .object_of_instance(i)
                    .filter(|&id| id != leader)
                    .and_then(|id| crate::play_input::PlayInput::object(&ui.sim, id))
            };
            let (picked, _, steps) = tsl_render::pick::pick_steps(&scene, &sarea.walkmesh, ray_from, ray_to, play.instance, &object_of);
            assert_eq!(
                picked,
                Some(door_id),
                "{side_label}: mouse_segment pick toward pr_tel_ring_dr MUST pick door_id ({door_id:#x}), not be stolen by pr_tel_ring_room! steps={steps:?}"
            );
        }

        // 2. Cantina -> Ring: closed door blocks `W`; pressing `E` opens `pr_tel_ring_dr`, then holding `W`
        //    literally walks straight through the flush doorway into the Octagon Ring!
        let cantina_stand = Vec3::new(door_pos.x, -21.15, door_pos.z);
        play.player.pos = cantina_stand;
        play.player.facing = std::f32::consts::FRAC_PI_2;
        play.follow.look_yaw = 0.0; // degrees: 0° = North (+Y)
        ui.sim.jump_player(cantina_stand);
        ui.sim.sync_player(cantina_stand, play.player.facing);

        // While closed, walking North is blocked at the door!
        for _ in 0..20 {
            let _ = ui.frame(dt, &mut scene, Some(&mut play), false);
            play.frame(&mut scene, glam::Vec2::new(0.0, 1.0), false, dt, true, ui.sim.runner.server.area.as_ref());
        }
        assert!(
            play.player.pos.y < -19.5,
            "Closed pr_tel_ring_dr MUST block walking North into the ring, got {:?}",
            play.player.pos
        );

        // Press `E` (`use_door_ahead`) facing North from Cantina side -> opens `pr_tel_ring_dr`!
        let open_line = tsl_render::overlay::Overlay::use_door_ahead(&mut ui, &play)
            .expect("use_door_ahead facing pr_tel_ring_dr from Cantina side must interact");
        assert!(
            open_line.contains("pr_tel_ring_dr") && open_line.contains("asked to open"),
            "Expected Cantina-side E to open pr_tel_ring_dr, got: {open_line}"
        );
        for _ in 0..45 {
            let _ = ui.frame(dt, &mut scene, Some(&mut play), false);
            play.frame(&mut scene, glam::Vec2::ZERO, false, dt, true, ui.sim.runner.server.area.as_ref());
        }
        let open_state_cantina = match ui.sim.runner.server.area.as_ref().unwrap().get(tsl_world::ObjectId(door_id)) {
            Some(tsl_sim::Thing::Door(d)) => d.open_state,
            _ => 0,
        };
        assert_ne!(open_state_cantina, 0, "pr_tel_ring_dr MUST commit open after Cantina-side E!");

        // Now hold `W` forward (North) -> Exile LITERALLY walks straight through the open door into the Ring!
        play.follow.look_yaw = 0.0;
        play.player.facing = std::f32::consts::FRAC_PI_2;
        for _ in 0..60 {
            play.follow.look_yaw = 0.0;
            let _ = ui.frame(dt, &mut scene, Some(&mut play), false);
            play.frame(&mut scene, glam::Vec2::new(0.0, 1.0), false, dt, true, ui.sim.runner.server.area.as_ref());
            if play.player.pos.y > -16.8 {
                break;
            }
        }
        assert!(
            play.player.pos.y > -17.0,
            "Holding W through OPEN pr_tel_ring_dr MUST walk Exile straight into Octagon Ring (y > -17.0), stuck at {:?}",
            play.player.pos
        );

        // 3. Ring -> Cantina (bidirectional!): turn South, close AND re-open `pr_tel_ring_dr` from inside
        //    the Ring via `use_door_ahead`, then hold `W` South to literally walk back into the Cantina!
        let ring_stand = Vec3::new(door_pos.x, -17.65, door_pos.z);
        play.player.pos = ring_stand;
        play.player.facing = -std::f32::consts::FRAC_PI_2;
        play.follow.look_yaw = 180.0; // degrees: 180° = South (-Y)
        ui.sim.jump_player(ring_stand);
        ui.sim.sync_player(ring_stand, play.player.facing);

        let close_line = tsl_render::overlay::Overlay::use_door_ahead(&mut ui, &play)
            .expect("use_door_ahead facing open pr_tel_ring_dr from Ring side must close");
        assert!(
            close_line.contains("pr_tel_ring_dr") && close_line.contains("asked to close"),
            "Expected Ring-side E on open door to close pr_tel_ring_dr, got: {close_line}"
        );
        for _ in 0..45 {
            let _ = ui.frame(dt, &mut scene, Some(&mut play), false);
            play.frame(&mut scene, glam::Vec2::ZERO, false, dt, true, ui.sim.runner.server.area.as_ref());
        }
        let state_closed = match ui.sim.runner.server.area.as_ref().unwrap().get(tsl_world::ObjectId(door_id)) {
            Some(tsl_sim::Thing::Door(d)) => d.open_state,
            _ => 99,
        };
        assert_eq!(state_closed, 0, "pr_tel_ring_dr MUST commit closed after Ring-side E!");

        // Re-open from Ring side via `E`!
        let reopen_line = tsl_render::overlay::Overlay::use_door_ahead(&mut ui, &play)
            .expect("use_door_ahead facing closed pr_tel_ring_dr from Ring side must open");
        assert!(
            reopen_line.contains("pr_tel_ring_dr") && reopen_line.contains("asked to open"),
            "Expected Ring-side E on closed door to open pr_tel_ring_dr, got: {reopen_line}"
        );
        for _ in 0..45 {
            let _ = ui.frame(dt, &mut scene, Some(&mut play), false);
            play.frame(&mut scene, glam::Vec2::ZERO, false, dt, true, ui.sim.runner.server.area.as_ref());
        }
        let state_reopened = match ui.sim.runner.server.area.as_ref().unwrap().get(tsl_world::ObjectId(door_id)) {
            Some(tsl_sim::Thing::Door(d)) => d.open_state,
            _ => 0,
        };
        assert_ne!(state_reopened, 0, "pr_tel_ring_dr MUST commit open again from Ring side!");

        // Hold `W` South -> Exile LITERALLY walks straight out of the Octagon back into the Cantina Lounge!
        play.player.facing = -std::f32::consts::FRAC_PI_2;
        for _ in 0..60 {
            play.follow.look_yaw = 180.0;
            let _ = ui.frame(dt, &mut scene, Some(&mut play), false);
            play.frame(&mut scene, glam::Vec2::new(0.0, 1.0), false, dt, true, ui.sim.runner.server.area.as_ref());
            if play.player.pos.y < -20.8 {
                break;
            }
        }
        let srv_after = ui.sim.position(ui.sim.pc).expect("server pc pos");
        assert!(
            play.player.pos.y < -20.5 && srv_after.y < -20.5,
            "Holding W South through OPEN pr_tel_ring_dr MUST walk Exile back into Cantina (client={:?}, server={srv_after:?})",
            play.player.pos
        );

        // 3b. Slow-walk (`walking = true`, `dt = 1/60`, natural FollowCamera without locking `look_yaw`)
        //     BOTH Cantina -> Ring and Ring -> Cantina at center & flanking doorway X offsets!
        let slow_dt = 1.0 / 60.0;
        for (dir_label, start_y, yaw_deg, facing_rad, target_y, expect_gt) in [
            ("Cantina->Ring", -21.15f32, 0.0f32, std::f32::consts::FRAC_PI_2, -17.0f32, true),
            ("Ring->Cantina", -17.00f32, 180.0f32, -std::f32::consts::FRAC_PI_2, -20.8f32, false),
        ] {
            for &start_x in &[28.10f32, 28.80, 29.50] {
                let start = Vec3::new(start_x, start_y, door_pos.z);
                play.player.pos = start;
                play.player.facing = facing_rad;
                play.follow.yaw = yaw_deg;
                play.follow.look_yaw = yaw_deg;
                play.motion.drive.reset();
                play.motion.control.reset_drive_acceleration();
                ui.sim.jump_player(start);
                ui.sim.sync_player(start, facing_rad);
                let mut trace = Vec::new();
                for step in 0..240 {
                    let _ = ui.frame(slow_dt, &mut scene, Some(&mut play), false);
                    play.frame(&mut scene, glam::Vec2::new(0.0, 1.0), true, slow_dt, true, ui.sim.runner.server.area.as_ref());
                    if step % 20 == 0 {
                        trace.push((step, play.player.pos.x, play.player.pos.y, play.player.facing.to_degrees(), play.follow.look_yaw));
                    }
                    let done = if expect_gt { play.player.pos.y > target_y } else { play.player.pos.y < target_y };
                    if done {
                        break;
                    }
                }
                let ok = if expect_gt { play.player.pos.y > target_y } else { play.player.pos.y < target_y };
                assert!(
                    ok,
                    "Slow-walk ({dir_label}, x={start_x:.2}) through OPEN pr_tel_ring_dr MUST pass cleanly without circling! end={:?}, trace={trace:?}",
                    play.player.pos
                );
            }
        }

        // 4. Verify Jax Vorn dialogue exit (`S_UFC_RING_RET` running outside `sim.frame`) STILL
        //    teleports cleanly back to `TEL_CANTINA_RETURN` even with stick drift held!
        let cantina_ret = Vec3::from(tsl_sim::phase_a::TEL_CANTINA_RETURN);
        tsl_sim::phase_a::walk_into_telos_dueling_ring(&mut ui.sim.runner);
        for _ in 0..3 {
            let _ = ui.frame(dt, &mut scene, Some(&mut play), false);
            play.frame(&mut scene, glam::Vec2::ZERO, false, dt, true, ui.sim.runner.server.area.as_ref());
        }
        assert!(play.player.pos.y > -17.0, "Re-entered ring cleanly, got {:?}", play.player.pos);
        assert!(
            tsl_sim::phase_a::run_custom_dialogue_script(&mut ui.sim.runner, "pr_tel_ring_ret", ann_id).is_some(),
            "pr_tel_ring_ret (S_UFC_RING_RET) on Jax Vorn must succeed"
        );
        for _ in 0..4 {
            let _ = ui.frame(dt, &mut scene, Some(&mut play), false);
            play.frame(&mut scene, glam::Vec2::new(0.25, 0.0), false, dt, true, ui.sim.runner.server.area.as_ref());
        }
        let srv_dlg = ui.sim.position(ui.sim.pc).expect("server pc pos after dialogue exit");
        assert!(
            play.player.pos.y < -20.0 && srv_dlg.y < -20.0,
            "Jax Vorn dialogue exit S_UFC_RING_RET must snap both client & server Exile to Cantina ({cantina_ret:?}) even with stick drift! client={:?} server={srv_dlg:?}",
            play.player.pos
        );
    }

    /// Round 10 `#501`/`#502` adversarial live save-rescue proof updated for the flush bidirectional
    /// `DOR_TEL14` door (`pr_tel_ring_dr`):
    /// 1. Loads the ACTUAL user save `000020 - Game19` (read-only from `%LOCALAPPDATA%\ProjectRedemption\saves`
    ///    when present — where raw saved Exile stood off-walkmesh at `[27.468, -12.078, 10.20]` with
    ///    legacy `pr_tel_ring_en` / `pr_tel_ring_ex` static doors!), plus
    /// 2. Runs a deterministic synthetic `[27.468, -12.078, 10.20]` legacy ring save on retail `207tel` —
    ///    proving in BOTH cases that legacy static `pr_ring_door` placeables are purged (0 ghosts!),
    ///    `pr_tel_ring_dr` exists and opens cleanly from inside the Ring, Exile stays safely walkable
    ///    inside the relocated Octagon, walks freely under held `W`, AND literally walks straight back
    ///    out through the open `pr_tel_ring_dr` door into the Cantina Swoop Lounge!
    #[test]
    fn round10_game19_legacy_ring_save_rescues_exile_into_octagon_walkable_and_exits_cleanly() {
        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let dt = 1.0 / 30.0;

        let verify_rescued_walk_and_exit =
            |ui: &mut crate::play_ui::PlayUi, play: &mut tsl_render::window::Play, scene: &mut tsl_render::scene::Scene, label: &str| {
                // 0. Zero legacy `pr_ring_door` placeables in Scene; real `pr_tel_ring_dr` exists!
                let ghost_ring_doors = scene
                    .instances
                    .iter()
                    .filter(|i| !i.hidden && i.attach.is_none() && i.placed.template.eq_ignore_ascii_case("pr_ring_door"))
                    .count();
                assert_eq!(ghost_ring_doors, 0, "{label}: ZERO visible legacy pr_ring_door placeables allowed!");

                // 1. Step 10 idle frames -> BOTH client & server Exile MUST stay inside the walkable Octagon!
                for f in 0..10 {
                    let _ = ui.frame(dt, scene, Some(play), false);
                    play.frame(scene, glam::Vec2::ZERO, false, dt, true, ui.sim.runner.server.area.as_ref());
                    let srv_pos = ui.sim.position(ui.sim.pc).expect("server pc pos");
                    assert!(
                        tsl_sim::phase_a::is_inside_telos_ring_octagon(play.player.pos.to_array())
                            && tsl_sim::phase_a::is_inside_telos_ring_octagon(srv_pos.to_array()),
                        "{label} frame {f}: Exile must stay safely inside the walkable Octagon, got client={:?} server={srv_pos:?}",
                        play.player.pos
                    );
                }

                // 2. Hold `W` forward (North) for 15 frames (0.5 s): MUST walk freely (> 0.5 m!)
                let pos_before_walk = play.player.pos;
                play.player.facing = std::f32::consts::FRAC_PI_2;
                for _ in 0..15 {
                    play.follow.look_yaw = 0.0;
                    let _ = ui.frame(dt, scene, Some(play), false);
                    play.frame(scene, glam::Vec2::new(0.0, 1.0), false, dt, true, ui.sim.runner.server.area.as_ref());
                }
                let walked_m = (play.player.pos - pos_before_walk).truncate().length();
                assert!(
                    walked_m > 0.5,
                    "{label}: rescued Exile MUST walk freely inside Octagon under held W (moved only {walked_m:.3} m from {pos_before_walk:?} -> {:?})",
                    play.player.pos
                );

                // 3. Step to South vestibule facing `pr_tel_ring_dr`, press `E` to open if closed,
                //    then hold `W` South to literally walk back out into the Cantina Swoop Lounge!
                let door_pos = Vec3::from(tsl_sim::phase_a::TEL_RING_DOOR_POS);
                let stand = Vec3::new(door_pos.x, -17.65, door_pos.z);
                play.player.pos = stand;
                play.player.facing = -std::f32::consts::FRAC_PI_2;
                play.follow.look_yaw = -std::f32::consts::FRAC_PI_2;
                ui.sim.jump_player(stand);
                ui.sim.sync_player(stand, play.player.facing);
                let line = Overlay::use_door_ahead(ui, play).expect("use_door_ahead on pr_tel_ring_dr");
                assert!(line.contains("pr_tel_ring_dr"), "{label}: expected E to target pr_tel_ring_dr, got {line}");
                for _ in 0..45 {
                    let _ = ui.frame(dt, scene, Some(play), false);
                    play.frame(scene, glam::Vec2::ZERO, false, dt, true, ui.sim.runner.server.area.as_ref());
                }
                // Walk straight out South through the open door!
                play.player.facing = -std::f32::consts::FRAC_PI_2;
                for _ in 0..60 {
                    play.follow.look_yaw = 180.0;
                    let _ = ui.frame(dt, scene, Some(play), false);
                    play.frame(scene, glam::Vec2::new(0.0, 1.0), false, dt, true, ui.sim.runner.server.area.as_ref());
                    if play.player.pos.y < -20.8 {
                        break;
                    }
                }
                let srv_after = ui.sim.position(ui.sim.pc).expect("server pc after exit");
                assert!(
                    play.player.pos.y < -20.5 && srv_after.y < -20.5,
                    "{label}: rescued Exile MUST walk cleanly out through open pr_tel_ring_dr to Cantina, client={:?} server={srv_after:?}",
                    play.player.pos
                );
            };

        // CASE A: Deterministic synthetic legacy ring save (`Exile` stranded at old `[28.5, -2.5, 10.20]`)!
        {
            let mut res = tsl_render::resources::Resources::new(
                &game,
                Some("207tel"),
                tsl_render::resources::DEFAULT_TEXTURE_PACK,
            )
            .expect("207tel res");
            let mut area = tsl_render::area::Area::load(&mut res, "207tel", true).expect("207tel area");
            let spot = area.entry.expect("207tel entry");
            let spawn = crate::stand_in(&mut res, &mut area, spot, true);
            let mut scene = tsl_render::scene::Scene::build(&mut res, &area, 0.0);
            let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play");
            play.driving = true;
            let mut ui = crate::play_ui::PlayUi::new(&game, None, "207tel", &scene, &play, None, (1280, 720), 56.0)
                .expect("207tel PlayUi");
            ui.sim.pack_mounted = true;
            ui.sim.runner.server.classic_vanilla_only = false;
            ui.sim.bootstrap_redeemed_party(&mut scene, play.player.pos, play.player.facing);
            ui.sim.ensure_phase_a();
            let _ = ui.sim.sync_area_placeables(&mut scene);

            // Rewind `pr_tel_ring_rm` AND Exile to the old `[28.5, -2.5, 10.20]` ring coords (outside new octagon!).
            let trapped_pos = Vec3::new(28.5, -2.5, 10.200);
            let rm_id = {
                let sarea = ui.sim.runner.server.area.as_ref().unwrap();
                sarea
                    .list
                    .iter()
                    .find_map(|&oid| match sarea.get(oid) {
                        Some(tsl_sim::Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(b"pr_tel_ring_rm") => Some(oid.0),
                        _ => None,
                    })
                    .unwrap()
            };
            ui.sim.runner.set_position(rm_id, [28.5, -2.5, 10.20]);
            ui.sim.runner.set_position(ui.sim.pc, trapped_pos.to_array());
            play.player.pos = trapped_pos;
            ui.sim.ensure_phase_a();
            verify_rescued_walk_and_exit(&mut ui, &mut play, &mut scene, "Synthetic legacy [28.5,-2.5]");
        }

        // CASE B: Real user save `000020 - Game19` (read-only from `%LOCALAPPDATA%\ProjectRedemption\saves`)!
        let game19 = crate::default_user_saves_dir().join("000020 - Game19");
        if game19.is_dir() {
            let save = tsl_formats::save::Save::open(&game19).expect("open real Game19");
            let module = save.info.as_ref().expect("savenfo").last_module.to_ascii_lowercase();
            if module == "207tel" {
                let mut res = tsl_render::resources::Resources::new(
                    &game,
                    Some(&module),
                    tsl_render::resources::DEFAULT_TEXTURE_PACK,
                )
                .expect("Game19 res");
                res.mount_save(&save);
                let mut area = tsl_render::area::Area::load(&mut res, &module, false).expect("Game19 area");
                let spawn = crate::load_save_objects(&mut res, &mut area, &save)
                    .expect("load_save_objects")
                    .expect("Game19 spawn");
                let mut scene = tsl_render::scene::Scene::build(&mut res, &area, 0.0);
                let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game))
                    .expect("Game19 play");
                play.driving = true;
                let mut ui = crate::play_ui::PlayUi::new(&game, Some(&game19), &module, &scene, &play, None, (1280, 720), 56.0)
                    .expect("Game19 PlayUi");
                ui.sim.pack_mounted = true;
                ui.sim.runner.server.classic_vanilla_only = false;
                ui.sim.ensure_phase_a();
                ui.sim.load_hold(&mut scene, Some(&mut play));
                let _ = ui.sim.sync_area_placeables(&mut scene);
                // Verify companions trapped in legacy Game19 are rescued outside the closed ring on load!
                for &cid in ui.sim.runner.server.party.creatures.iter().skip(1) {
                    if let Some(cpos) = ui.sim.position(cid) {
                        assert!(
                            cpos.y < -19.8,
                            "Real Game19 companion {cid:#x} must be rescued outside the closed ring on load, got {cpos:?}"
                        );
                    }
                }
                verify_rescued_walk_and_exit(&mut ui, &mut play, &mut scene, "Real User Save 000020 - Game19");

                // Also verify zero duplicate ghost rings & 1 real DOR_TEL14 door on real Game19!
                let visible_rooms = scene
                    .instances
                    .iter()
                    .filter(|i| !i.hidden && i.attach.is_none() && i.placed.template.eq_ignore_ascii_case("pr_tel_ring_room"))
                    .count();
                assert_eq!(visible_rooms, 1, "Real Game19 must have EXACTLY 1 visible pr_tel_ring_room");
                let visible_doors = scene
                    .instances
                    .iter()
                    .filter(|i| !i.hidden && i.attach.is_none() && i.placed.kind == tsl_render::area::ObjectKind::Door && i.placed.template.eq_ignore_ascii_case("pr_tel_ring_dr"))
                    .count();
                assert_eq!(visible_doors, 1, "Real Game19 must have EXACTLY 1 visible DOR_TEL14 door pr_tel_ring_dr");
            }
        }
    }
}
