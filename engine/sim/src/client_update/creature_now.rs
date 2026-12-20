//! Log lines (`ClientState::note` through visit.rs): one per 'U' that carries attacks, an action
//! a new path or a change of the looping visuals, and one per write carried out; the per-bit
//! counts of every 'U' and the not-modelled names in the visit's tallies.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use tsl_combat::cast::field as cast;
use tsl_net::ids::{ClientId, OBJECT_INVALID, ServerId};
use tsl_net::schedule::compare::{CreatureLuo, CreatureNow, Outcome, VisibleGroup};
use tsl_net::update::{self, ActionTarget, Attack, CreatureAnimation, Party, Path, UpdateObject, Vfx};
use tsl_world::ObjectId;
use tsl_world::creature_new::{DETECT_MODE, STEALTH_EXTRA, STEALTH_MODE};

use crate::area::Thing;
use crate::script::Runner;

/// The names of the fields this file cannot answer from the simulation, each counted when passed.
pub mod unmapped {
    pub const V_C4: &str = "CreatureNow.v_c4";
    pub const RATES: &str = "CreatureNow.floats";
    pub const FOLLOW_RATE: &str = "CreatureNow.floats[0]";
    pub const FACTION: &str = "CreatureNow.singleton, leader_is_self (CSWSFaction's member list: tsl-sim keeps none; the area's creatures of the faction index, in id order)";
    pub const COMMANDER: &str = "'U' 0x4000: creature";
    pub const ATTACKS_PAST_SEVEN: &str = "'U' 0x4: the combat round's above 6 (GetAttack reads past the seventh attack into the round's other fields; tsl-world's round bytes read)";
}

/// What one creature's compare, 'U' and store read, beyond tsl-net's `CreatureNow`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    pub creature: CreatureNow,
    /// `ObjectNow.speed`: as a float.
    pub speed: f32,
    /// with each entry's BYTE +8 (the store keeps it, a beam's 'U' sends it).
    pub effects: Vec<(u16, u32, u8)>,
}

/// The creature's as each of tsl-sim's two fields last showed it, and the one chosen (by
/// creature id; started again in each module, where the ids repeat).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    module: Option<u64>,
    shown: HashMap<u32, (u32, u32, u32)>,
}

impl History {
    /// A new module (ClearPlayerOnDestroyGame's count `clears`): the ids start again.
    pub fn module(&mut self, clears: u64) {
        if self.module != Some(clears) {
            self.module = Some(clears);
            self.shown.clear();
        }
    }
}

/// The writes and make into objects during a frame, and the looping
/// visuals the 'U' records sent: read back by the rest of the frame (`Now`'s path flag, the
/// writer's ) and carried out on the simulation once the frame is built (`apply`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Writes {
    /// : `*(path + 0x23c) = 0` (the creature).
    pub path_flag_cleared: BTreeSet<u32>,
    pub trap_2f8: Vec<(u32, u32)>,
    pub jump_flag_cleared: BTreeSet<u32>,
    /// The 'U' records' 0x8 deltas (creature, kind 'A' or 'D', entry): tsl-sim's Visuals hands
    /// them to the viewer (vfx.rs: the LUO's list is what was sent).
    pub visuals: Vec<(u32, u8, Vfx)>,
    /// The log lines for them.
    pub notes: Vec<String>,
}

/// What the creature blocks of the 'U' records carried, counted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Every 'U' record's mask bits, by the object's type BYTE and the bit.
    pub bits: BTreeMap<(u8, u32), u64>,
    /// Creature 'U' records with the 0x4 block's attacks, action, target and a path (points).
    pub attacks: u64,
    pub actions: u64,
    pub targets: u64,
    pub paths: u64,
    /// The 0x8 records: entries added and deleted.
    pub visuals_added: u64,
    pub visuals_deleted: u64,
    /// The writes carried out.
    pub path_flags_cleared: u64,
    pub jump_flags_cleared: u64,
    pub traps_synced: u64,
}

impl Tally {
    /// One 'U' record's bits.
    pub fn record(&mut self, object_type: u8, mask: u32) {
        for b in 0..32 {
            let bit = 1u32 << b;
            if mask & bit != 0 {
                *self.bits.entry((object_type, bit)).or_default() += 1;
            }
        }
    }

    /// The lines: `client update: 'U' bits: creature 0x1 n, ...; door ...` and the creature
    /// blocks' counts.
    pub fn lines(&self) -> Vec<String> {
        let mut by_type: BTreeMap<u8, Vec<String>> = BTreeMap::new();
        for (&(t, bit), n) in &self.bits {
            by_type.entry(t).or_default().push(format!("{bit:#x} {n}"));
        }
        let parts: Vec<String> = by_type.iter().map(|(t, v)| format!("{} {}", super::create::type_name(*t), v.join(", "))).collect();
        vec![
            format!("client update: 'U' bits: {}", if parts.is_empty() { "none".into() } else { parts.join("; ") }),
            format!(
                "client update: 'U' creature blocks: attacks {}, actions {}, targets {}, paths {}, looping visuals added {} deleted {}; writes: path flag cleared {}, cleared {}, trigger set {}",
                self.attacks, self.actions, self.targets, self.paths, self.visuals_added, self.visuals_deleted, self.path_flags_cleared, self.jump_flags_cleared, self.traps_synced
            ),
        ]
    }
}

// --- the creature's fields ------------------------------------------------------------------------

fn object_field(c: &crate::area::Creature, offset: u16, constructed: u32) -> u32 {
    c.data.combat_round.creature_fields.iter().find(|f| f.0 == offset).map_or(constructed, |f| f.1)
}

fn path_info(runner: &Runner, id: u32) -> Option<&crate::path::PathRequest> {
    runner.server.state(id).and_then(|s| s.motion.path.as_ref())
}

fn path_word(runner: &Runner, id: u32, offset: usize) -> u32 {
    path_info(runner, id).map_or(0, |p| p.info.u(offset))
}

/// The point `i` (0-based) of the smoothed path: its x and y bits (None: no block or past it).
fn path_point(runner: &Runner, id: u32, i: usize) -> Option<[u32; 2]> {
    let block = path_info(runner, id)?.info.loaded(tsl_walkmesh::pathfind::field::SMOOTH)?;
    Some([*block.words.get(2 * i)?, *block.words.get(2 * i + 1)?])
}

/// `last_point(n)`: entries n * 2 - 2 and n * 2 - 1 of the path's array, the
/// point the compare reads when the creature moves and the path's count is not 0.
pub fn last_point(runner: &Runner, id: u32, n: u16) -> Option<[f32; 2]> {
    let i = usize::from(n).checked_sub(1)?;
    path_point(runner, id, i).map(|p| p.map(f32::from_bits))
}

/// The the compare and the 'U' read (module notes: tsl-sim keeps it twice).
fn animation(runner: &Runner, id: u32, history: &mut History) -> u32 {
    let object = runner.thing(id).map_or(0, |t| t.object().animation);
    let (first, from) = super::create::creature_animation(runner, id);
    if from == super::create::AnimationFrom::Dead {
        return first;
    }
    let Some(state) = runner.server.state(id) else { return first };
    let motion = state.motion.animation;
    // Prioritize combat rounds, death, and debilitated poses (paralyze, disabled/droid-stun,
    // horror, stun, choke, knockdown, sleep/stasis) so same-tick ClearAllActions (`RUN -> PAUSE`)
    // never overwrites a newly applied debilitation animation.
    let combat_or_death = matches!(
        object,
        0x2719
            | 0x277d
            | 0x2716
            | 0x2718
            | 0x27ac
            | 0x274a
            | 0x2785
            | 0x2786
            | 0x278c
            | 0x2799
            | 0x279a
            | 0x279b
            | 0x27a6
            | 0x28a0
            | 0x28a1
            | 0x28a2
            | 0x28b0
            | 0x28b2
    );
    let chosen = match history.shown.get(&id) {
        None => first,
        Some(&(_, o, _)) if o != object && combat_or_death => object,
        Some(&(m, _, _)) if m != motion => motion,
        Some(&(_, o, _)) if o != object => object,
        Some(&(_, _, c)) => c,
    };
    history.shown.insert(id, (motion, object, chosen));
    chosen
}

fn speeds(c: &crate::area::Creature, skipped: &mut Vec<&'static str>) -> Option<[f64; 2]> {
    let Some(s) = c.data.stats.speeds else {
        skipped.push(unmapped::RATES);
        return None;
    };
    let feats = &c.data.stats.rules.feats;
    let factor = tsl_walkmesh::walk::speed_factor(f32::from_bits(c.data.effect_fields.movement_rate), feats.contains(&0xc3));
    let follower = c.data.field(tsl_world::creature_new::ACTIVITIES, 4) & 1 != 0 && !feats.contains(&0xc5);
    let walk = tsl_walkmesh::walk::walk_speed(f32::from_bits(s.walk), factor, || {
        if follower {
            skipped.push(unmapped::FOLLOW_RATE);
        }
        None
    });
    let run = tsl_walkmesh::walk::run_speed(f32::from_bits(s.run), factor);
    Some([f64::from(walk), f64::from(run)])
}

/// The faction's member list as tsl-sim can give it: the area's creatures whose stats' is
/// the creature's, in id order (the order LoadGIT joins them in: script_factions.rs's rule), and
/// whether the faction is an NPC faction (1 to the faction table's count).
fn faction_members(runner: &Runner, id: u32) -> Option<(Vec<u32>, bool)> {
    let index = runner.creature_of(id)?.data.stats.faction;
    let area = runner.server.area.as_ref()?;
    let mut members: Vec<u32> = area
        .objects
        .iter()
        .filter_map(|(o, t)| match t {
            Thing::Creature(c) if c.data.stats.faction == index => Some(o.0),
            _ => None,
        })
        .collect();
    members.sort_unstable();
    let npc = (1..=runner.server.factions.count).contains(&(index as i32));
    Some((members, npc))
}

fn party_of(runner: &Runner, id: u32) -> Option<(u32, bool)> {
    let (members, npc) = faction_members(runner, id)?;
    let pc_flag = |m: u32| runner.creature_of(m).is_some_and(|c| c.data.stats.is_pc != 0);
    let leader = if npc {
        let mut best = 0.0f32;
        let mut leader = OBJECT_INVALID;
        for &m in &members {
            if let Some(c) = runner.creature_of(m) {
                let weight = f32::from_bits(c.data.stats.challenge_rating);
                if best < weight {
                    best = weight;
                    leader = m;
                }
            }
        }
        leader
    } else {
        members.iter().copied().find(|&m| pc_flag(m)).unwrap_or(OBJECT_INVALID)
    };
    let mut players = 0;
    let mut singleton = true;
    for &m in &members {
        if pc_flag(m) {
            players += 1;
        }
        if players > 1 {
            singleton = false;
            break;
        }
    }
    Some((leader, singleton))
}

/// What the compare, the store and the 'U' writer read of
/// creature `id`: visit.rs's `CreatureNow` fields of wave 1 (create.rs's and visit.rs's), then this
/// file's (the module notes' table). `pc` is the player's game object; `luo` the LUO, whose values
/// are taken where the simulation holds none (each name pushed to `skipped`); `writes` the writes
/// this frame made so far.
pub fn now(runner: &Runner, id: u32, pc: u32, luo: &CreatureLuo, history: &mut History, writes: &Writes, skipped: &mut Vec<&'static str>) -> Option<Now> {
    let mut c = super::visit::creature_now(runner, id, pc, luo, skipped)?;
    let cr = runner.creature_of(id)?;
    let state = runner.server.state(id);
    c.anim = animation(runner, id, history);
    // : the looping visuals (id, object, BYTE).
    let effects = cr.data.effect_fields.looping_visuals.clone();
    c.effects = effects.iter().map(|&(i, v, _)| (i, v)).collect();
    // A creature the combat code has locked on an object (AIActionPhysicalAttacks's engage: SetLockOrientationToObject
    // ) reports it; one that never was keeps OBJECT_INVALID and the field stays counted as unmapped.
    c.v_c4 = crate::object_ai::locked_on(runner, id);
    if c.v_c4 == OBJECT_INVALID {
        skipped.push(unmapped::V_C4);
    }
    // : the drive.
    c.d1138 = state.map_or(0, |s| s.motion.driving);
    c.x_8c = path_word(runner, id, tsl_walkmesh::pathfind::field::SMOOTH_COUNT) as i32;
    c.x_28 = path_word(runner, id, tsl_walkmesh::move_to_point::move_field::CLIENT_PATH);
    c.x_23c = if writes.path_flag_cleared.contains(&id) { 0 } else { path_word(runner, id, PATH_FLAG) };
    let n = ((c.x_8c - (c.x_8c >> 31)) >> 1) as u16;
    c.stored_path_end = if n == 0 { None } else { last_point(runner, id, n) };
    if let Some(f) = speeds(cr, skipped) {
        c.floats = f;
    }
    // The 0x4000 block: compared, stored and written only for the player's own creature.
    c.flag_40 = c.w1114 & 0x40 == 0x40;
    c.d1038 = cr.data.field(0x1038, 4);
    if id == pc
        && let Some((leader, singleton)) = party_of(runner, id)
    {
        c.leader_is_self = leader == id;
        c.singleton = u32::from(singleton);
        skipped.push(unmapped::FACTION);
    }
    let detect_mode = {
        let m = cr.data.field(DETECT_MODE, 1) as u8;
        if c.anim == 10000 && m != 1 { 2 } else { m }
    };
    c.detect = update::detect_byte(detect_mode, cr.data.field(STEALTH_MODE, 1) as u8, cr.data.field(0x512, 1) as u8);
    let speed = f32::from_bits(object_field(cr, 0xdc, 1.0f32.to_bits()));
    Some(Now { creature: c, speed, effects })
}

pub const PATH_FLAG: usize = 0x23c;

/// writes, kept for the frame and the simulation (`apply`).
pub fn compared(runner: &Runner, id: u32, out: &Outcome, writes: &mut Writes) {
    if out.clear_path_flag && path_word(runner, id, PATH_FLAG) != 0 && writes.path_flag_cleared.insert(id) {
        writes.notes.push(format!("client update: compare clears creature {id:#x}'s path flag"));
    }
    if let Some(v) = out.set_trap_2f8 {
        writes.trap_2f8.push((id, v));
        writes.notes.push(format!("client update: compare sets trigger {id:#x}'s to its trap creator's faction {v}"));
    }
}

/// The 'U' writer's creature blocks: the 0x4
/// extras (the combat round's attacks for 0x2719 and 0x277d, the action and its object, the
/// target and ), the 0x8 delta (the LUO's list against the creature's), the path (0x4), the
/// creature fields. `u` holds the common part already; `now` is this visit's values, `luo` the
/// LUO as it stands before the store. The writer's clear and the 0x8 delta go to `writes`.
#[allow(clippy::too_many_arguments)]
pub fn fill(runner: &Runner, id: u32, pc: u32, area: u32, now: &Now, luo: &CreatureLuo, vis: &VisibleGroup, u: &mut UpdateObject, writes: &mut Writes, tally: &mut Tally, skipped: &mut Vec<&'static str>) {
    let Some(cr) = runner.creature_of(id) else { return };
    let c = &now.creature;
    let mask = u.mask;
    let anim = c.anim as u16;
    let own = id == pc;
    let tag = String::from_utf8_lossy(&cr.data.object.tag).into_owned();
    u.animation = anim;
    u.anim_speed = now.speed.to_bits();
    // 0x2: GetLockOrientationToObject.
    u.orientation_target = Some(ServerId(c.v_c4).client());
    // 0x4's creature part (after the animation WORD).
    let mut a = CreatureAnimation { action_object: ClientId::INVALID, ..CreatureAnimation::default() };
    if update::anim_sends_attacks(anim) {
        let round = &cr.data.combat_round;
        let byte = round.get(0xabc, 1) as u8;
        if byte > 6 {
            skipped.push(unmapped::ATTACKS_PAST_SEVEN);
        }
        a.attack_byte = byte;
        a.attacks = (0..=byte).map(|i| attack(round, i)).collect();
        if mask & 4 != 0 {
            tally.attacks += 1;
            let targets: Vec<String> = a.attacks.iter().map(|x| format!("{:#x}", x.target.server().raw())).collect();
            writes.notes.push(format!("client update: 'U' creature {id:#x} \"{tag}\" animation {anim:#x}: the combat round's {} attacks on {}", byte as u32 + 1, targets.join(", ")));
        }
    }
    if update::anim_sends_action(anim) {
        a.action = object_field(cr, cast::SPELL.0, u32::MAX);
        a.action_object = if a.action == 0x31 {
            // CSWInventory::GetItemInSlot(0x10): the item's id, or OBJECT_INVALID.
            ServerId(cr.data.equipment.iter().find(|(m, _)| *m == 0x10).map_or(OBJECT_INVALID, |(_, i)| i.object.id.0)).client()
        } else {
            ServerId(cr.data.field(cast::IMPACT_OBJECT.0, 4)).client()
        };
        if mask & 4 != 0 {
            tally.actions += 1;
        }
    }
    if update::anim_sends_target(anim) {
        let target = object_field(cr, cast::TARGET.0, OBJECT_INVALID);
        a.target = Some(if target == OBJECT_INVALID {
            ActionTarget::Point([cast::LOCATION_X, cast::LOCATION_Y, cast::LOCATION_Z].map(|f| object_field(cr, f.0, 0)))
        } else {
            ActionTarget::Object(ServerId(target).client())
        });
        a.dword_1ec = object_field(cr, cast::TRAVEL_MS.0, 0);
        if mask & 4 != 0 {
            tally.targets += 1;
        }
    }
    if mask & 4 != 0 && update::anim_sends_action(anim) {
        writes.notes.push(format!(
            "client update: 'U' creature {id:#x} \"{tag}\" animation {anim:#x}: action {:#x} object {:#x}, target {:?}, {}",
            a.action,
            a.action_object.server().raw(),
            a.target,
            a.dword_1ec
        ));
    }
    u.creature_animation = Some(a);
    // 0x8: the delta of the LUO's list against the creature's, each entry keyed
    // by its own address (the pending list is unique by entry and kind).
    if mask & 8 != 0 {
        let entry = |key: u32, &(i, object, byte8): &(u16, u32, u8)| Vfx { key, id: i, object: ServerId(object).client(), byte8, beam: tsl_net::rest::is_beam(i) };
        let current: Vec<Vfx> = now.effects.iter().enumerate().map(|(k, e)| entry(k as u32, e)).collect();
        let last: Vec<Vfx> = luo.effects.iter().enumerate().map(|(k, e)| entry(0x1000_0000 + k as u32, e)).collect();
        u.effects = update::effect_delta(&current, &last);
        for (kind, v) in &u.effects {
            writes.visuals.push((id, *kind, *v));
            if *kind == b'A' {
                tally.visuals_added += 1;
            } else {
                tally.visuals_deleted += 1;
            }
        }
        let parts: Vec<String> = u.effects.iter().map(|(k, v)| format!("{} {}", *k as char, v.id)).collect();
        writes.notes.push(format!("client update: 'U' creature {id:#x} \"{tag}\" looping visuals: {}", if parts.is_empty() { "none (the lists differ by duplicates only)".into() } else { parts.join(", ") }));
    }
    // 0x4: the path (after the 0x10 block, which a creature has not).
    let start = path_word(runner, id, crate::walk::WALK_INDEX) as i32;
    let flag_113c = runner.server.state(id).is_some_and(|s| s.actions.jumped) && !writes.jump_flag_cleared.contains(&id);
    let mut path = Path {
        byte_28: c.x_28 as u8,
        own_creature: own,
        flag_113c: u32::from(flag_113c),
        stationary: update::animation_stationary(anim),
        count_8c: c.x_8c,
        start_9c: start,
        bool_1138: c.d1138,
        float_1130: runner.server.state(id).map_or(1.0f32, |s| s.motion.drive_factor).to_bits(),
        points: Vec::new(),
        point_z: Vec::new(),
    };
    if !path.stationary {
        let (s, n) = path.range();
        if n >= s && s >= 0 {
            path.points = (s..n).filter_map(|i| path_point(runner, id, i as usize)).map(|p| (p[0], p[1])).collect();
        }
    }
    if mask & 4 != 0 {
        let (byte, cleared) = path.flag();
        if cleared && writes.jump_flag_cleared.insert(id) {
            writes.notes.push(format!("client update: 'U' writer clears creature {id:#x}'s (the path byte {:#x} not sent)", path.byte_28));
        }
        let _ = byte;
        if !path.points.is_empty() {
            tally.paths += 1;
            let end = path.points.last().map(|&(x, y)| (f32::from_bits(x), f32::from_bits(y)));
            if luo.path_end[..2] != c.stored_path_end.unwrap_or([0.0; 2]) || c.x_23c != 0 {
                writes.notes.push(format!("client update: 'U' creature {id:#x} \"{tag}\" path: {} points from index {} to {end:?}", path.points.len(), path.range().0));
            }
        }
    }
    u.path = path;
    // The creature fields after the path.
    let ac = &mut u.creature;
    ac.w1114 = c.w1114;
    ac.b1116 = c.b1116;
    ac.w1120 = c.w1120;
    ac.ai_reputation = c.reputation;
    ac.b511 = c.b511;
    ac.bool_11e4 = cr.data.field(STEALTH_EXTRA, 4);
    ac.bool_520 = c.d520;
    ac.id_1118 = if c.b1116 == 2 { ServerId(c.d1118).client() } else { ClientId::default() };
    ac.floats_100 = [(c.floats[0] as f32).to_bits(), (c.floats[1] as f32).to_bits()];
    ac.area = ServerId(area).client();
    let p = cr.data.object.position();
    // 0x200: `_ftol2` (truncation) of x and y.
    ac.tile = [p[0] as i32 as u32, p[1] as i32 as u32];
    ac.hit_points = [c.hp_9c as u16, c.hp_e4 as u16, c.hp_e8 as u16, c.hp_98 as u16];
    ac.force_points = [c.s_130 as u16, c.s_12e as u16, c.s_132 as u16, c.max_force as u16];
    ac.names = Some((super::create::wire(&cr.data.stats.first_name), super::create::wire(&cr.data.stats.last_name)));
    let commander = (c.d1038 != 0).then(|| {
        let by = cr.data.field(0x1034, 4);
        match runner.creature_of(by) {
            Some(b) => (ServerId(by).client(), super::create::wire(&b.data.stats.first_name), super::create::wire(&b.data.stats.last_name)),
            None => {
                if mask & 0x4000 != 0 {
                    skipped.push(unmapped::COMMANDER);
                }
                (ServerId(by).client(), Default::default(), Default::default())
            }
        }
    });
    ac.party = Party {
        bool_10e8: c.d10e8,
        flag_40: c.flag_40,
        singleton: c.singleton,
        leader: c.leader_is_self,
        bool_1038: c.d1038,
        commander,
        bool_10f8: cr.data.effect_fields.diseased,
        bool_10f4: cr.data.effect_fields.poisoned,
    };
    // 0x8000: [1, 1, the module's count] for the player's own creature, else the element's bits
    // 1, 0 and 4 (0, 0, 0 without one); nothing without a player creature.
    ac.visibility = vis.player_creature.map(|p| {
        if p == id {
            [1, 1, vis.module_count.unwrap_or(0)]
        } else {
            vis.element.map_or([0; 3], |e| [u32::from((e >> 1) & 1), u32::from(e & 1), u32::from((e >> 4) & 1)])
        }
    });
    ac.detect = c.detect;
    ac.damage_level = c.damage_level;
    ac.sheet = tsl_net::update::Sheet {
        w0e0: c.s_e0,
        s0e4: c.s_text_e4.clone(),
        b0ec: c.s_ec,
        b064: c.s_64,
        w18a: c.s_18a as u16,
        w18c: c.s_18c as u16,
        d1110: c.d1110,
        tag: c.text_18.clone(),
        bool_f8: c.d_f8,
        classes: c.class_ids.iter().copied().zip(c.class_levels.iter().copied()).collect(),
    };
}

fn attack(round: &tsl_world::round::CombatRound, i: u8) -> Attack {
    let shorts: [i16; 14] = std::array::from_fn(|k| round.attack_get(i, 0x1c + 2 * k, 2) as u16 as i16);
    Attack {
        target: ServerId(round.attack_get(i, 0xc, 4)).client(),
        w12: round.attack_get(i, 0x12, 2) as u16,
        w14: round.attack_get(i, 0x14, 2) as u16,
        w08: round.attack_get(i, 0x8, 2) as u16,
        b5c: round.attack_get(i, 0x5c, 1) as u8,
        w64: round.attack_get(i, 0x64, 2) as u16,
        damage: update::attack_damage(&shorts),
        b40: round.attack_get(i, 0x40, 4),
        b48: round.attack_get(i, 0x48, 4),
        b3a: round.attack_get(i, 0x3a, 1) as u8,
    }
}

/// The 0x8000 group's module count for the player's own creature: CExoArrayList::Count of its id
/// in the module's list (the creatures under sanctuary, `Server::sanctuary`).
pub fn module_count(runner: &Runner, id: u32) -> u32 {
    runner.server.sanctuary.iter().filter(|&&s| s == id).count() as u32
}

/// The frame's writes carried out on the simulation (after the frame: the frame read them back
/// through `Writes`), their lines into `notes` and their counts into `tally`.
pub fn apply(runner: &mut Runner, writes: Writes, tally: &mut Tally, notes: &mut Vec<String>) {
    for id in &writes.path_flag_cleared {
        if let Some(p) = runner.server.state_mut(*id).motion.path.as_mut() {
            p.info.set(PATH_FLAG, 0);
        }
        tally.path_flags_cleared += 1;
    }
    for &(id, v) in &writes.trap_2f8 {
        if let Some(Thing::Trigger(t)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
            t.faction = v;
        }
        tally.traps_synced += 1;
    }
    for id in &writes.jump_flag_cleared {
        runner.server.state_mut(*id).actions.jumped = false;
        tally.jump_flags_cleared += 1;
    }
    for &(id, kind, v) in &writes.visuals {
        runner.server.vfx.sent_by_update(id, kind, v.id, v.object.server().raw(), v.byte8);
    }
    notes.extend(writes.notes);
}
