//! **The host.** The handler's loads and stores are the client creature's fields at the game's offsets:
//!
//! The handler declines part way through one record shape (a stationary path kept without its points read), so the
//! steps are applied to a copy of the creature and the scene's part is run only when the record was applied whole.
//!
//! **What reaches the scene** (the rest is stored, or counted by name in the tally line):
//! - dispatch table `AddFireForgetAnimation` with the attack data of an attack animation (0x2719, 0x277d): the round's
//! swings, with the row the server's attack
//! pick asked of the client creature (`Updates::attack_rows`).
//! - `SetCombatState`: the combat stance and the items powered (`Scene::client_combat`).
//!
//! Log lines: `ui: client: U creature 0x.. "tag" mask 0x..: <what reached the scene>` per record that changed the
//! scene, ui: client: U creature... declined: <why> per record declined, and every 10 s and at exit ui: client:
//! creature 'U':... with the counts.

use std::collections::{BTreeMap, HashMap};

use tsl_net::client::creature_apply::{self, AttackBlock, Base, Field, Step, Test, UpdateHost, Width};
use tsl_net::client::world::Applied;
use tsl_net::toserver::Decline;
use tsl_net::update::{UpdateObject, Vfx};

use crate::client_anim::{AnimSet, AnimTable};
use crate::render_client::{ClientIo, ClientObject, ID_MASK, INVALID, Kind, RenderClient};

/// The animations that bring their round's attacks.
const ATTACKS: [u16; 2] = [0x2719, 0x277d];

/// What the client creature holds that `ClientObject` does not: the fields of the blocks it points to, its path, its
/// perception list and its party status.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreatureBlock {
    pub other: HashMap<(Base, u32), u32>,
    pub texts: HashMap<Field, Vec<u8>>,
    /// The path, as EvaluateNewWayPoints was handed them.
    pub path: Vec<[u32; 3]>,
    /// The perception list: the id and the flag BYTE of each entry.
    pub perception: Vec<(u32, u8)>,
    pub party_status: bool,
    /// The 0x400 bit has brought the hit points at least once.
    pub hit_points_sent: bool,
    /// 'U' records applied to the creature.
    pub records: u64,
}

impl CreatureBlock {
    /// Stats : the current hit points the client was last sent (a short), once a 0x400 came.
    pub fn hit_points(&self) -> Option<i16> {
        self.hit_points_sent.then(|| self.other.get(&(Base::Stats, 0x4c)).copied().unwrap_or(0) as u16 as i16)
    }
}

/// Counts of the creature 'U' records and their steps.
#[derive(Clone, Debug, Default)]
pub struct UpdateTally {
    pub applied: u64,
    pub declined: BTreeMap<String, u64>,
    /// Records for a creature the client does not have (the handler reads them and writes nothing).
    pub not_held: u64,
    /// Records by mask.
    pub masks: BTreeMap<u32, u64>,
    /// The scene's part: positions put at once (and of them, the driven creature's left to --play), facings,
    /// animations, looping animations, attack rounds (and of them, with no row picked), combat states.
    pub placed: u64,
    pub placed_driven: u64,
    pub faced: u64,
    pub animated: u64,
    pub looped: u64,
    pub rounds: u64,
    pub rounds_without_row: u64,
    pub combat_states: u64,
    /// Steps stored or with no effect on the scene yet, by name.
    pub steps: BTreeMap<&'static str, u64>,
}

impl UpdateTally {
    fn count(&mut self, what: &'static str) {
        *self.steps.entry(what).or_default() += 1;
    }
}

/// The creature 'U' state of the render client.
#[derive(Clone, Debug, Default)]
pub struct Updates {
    /// Each client creature's [`CreatureBlock`], by id (server form).
    pub blocks: HashMap<u32, CreatureBlock>,
    pub tally: UpdateTally,
    /// The row and the milliseconds of the last attack animation the server's round picked on each attacker's client
    /// creature (tsl-sim's `client_attacks`, CSWSCombatRound's call into the client creature for its animation: the
    /// 'U' attack data carries no row). Set by the viewer as the server's frames pick them.
    pub attack_rows: HashMap<u32, (u16, u32)>,
    /// The client's party (`CClientExoApp::GetSWParty`: CSWParty's members, the first the leader): the viewer gives the
    /// server's party table, which CSWParty::SetLeader and AddCharacter write in the engine too.
    pub party: Vec<u32>,
}

impl Updates {
    /// The tally lines (every 10 s and at exit).
    pub fn lines(&self) -> Vec<String> {
        let t = &self.tally;
        let declined: u64 = t.declined.values().sum();
        if t.applied == 0 && declined == 0 && t.not_held == 0 {
            return Vec::new();
        }
        let mut out = vec![format!(
            "ui: client: creature 'U': {} applied, {declined} declined, {} for a creature the client does not have; scene: {} placed at once ({} of the driven creature left to --play), {} facings, {} animations, {} looping animations, {} attack rounds ({} with no row picked), {} combat states",
            t.applied, t.not_held, t.placed, t.placed_driven, t.faced, t.animated, t.looped, t.rounds, t.rounds_without_row, t.combat_states
        )];
        for (why, n) in &t.declined {
            out.push(format!("ui: client: creature 'U' declined x{n}: {why}"));
        }
        if !t.masks.is_empty() {
            let masks: Vec<String> = t.masks.iter().map(|(m, n)| format!("{m:#x} x{n}")).collect();
            out.push(format!("ui: client: creature 'U' masks: {}", masks.join(", ")));
        }
        if !t.steps.is_empty() {
            let steps: Vec<String> = t.steps.iter().map(|(k, n)| format!("{k} x{n}")).collect();
            out.push(format!("ui: client: creature 'U' steps stored or not drawn: {}", steps.join(", ")));
        }
        out
    }
}

/// What the scene creature shows when the record comes:, and the anim set the tests read.
#[derive(Clone, Copy, Debug)]
struct Showing {
    current: u16,
    looping: u16,
    set: AnimSet,
}

/// The handler's [`UpdateHost`] over a copy of the client creature (its `ClientObject` and [`CreatureBlock`]), the
/// client's player creature, party, items and module, and the scene creature's animation; every step recorded in order.
struct Host<'a> {
    o: Option<ClientObject>,
    b: CreatureBlock,
    showing: Showing,
    table: &'a AnimTable,
    player_raw: Option<u32>,
    module: bool,
    party: &'a [u32],
    equipped: BTreeMap<u32, u32>,
    items: &'a HashMap<u32, crate::client_appearance::ClientItem>,
    appearance: Option<f64>,
    peek: &'a dyn crate::server_peek::ServerPeek,
    steps: Vec<Step>,
}

fn masked(value: u32, width: Width) -> u32 {
    match width {
        Width::U8 => value & 0xff,
        Width::U16 => value & 0xffff,
        Width::U32 | Width::Text => value,
    }
}

impl Host<'_> {
    fn store(&mut self, field: Field, value: u32) {
        let (base, offset, width) = field.at();
        let value = masked(value, width);
        match (base, field) {
            (_, Field::PerceptionId(i)) => {
                if let Some(e) = self.b.perception.get_mut(usize::from(i)) {
                    e.0 = value;
                }
            }
            (_, Field::PerceptionBits(i)) => {
                if let Some(e) = self.b.perception.get_mut(usize::from(i)) {
                    e.1 = value as u8;
                }
            }
            (Base::Creature, Field::Id) => {
                if let Some(o) = self.o.as_mut() {
                    o.block.id = value;
                }
            }
            (Base::Creature, Field::ZSource) => {
                if let Some(o) = self.o.as_mut() {
                    o.block.area = value;
                }
            }
            (Base::Creature, Field::Position(n)) => {
                if let Some(o) = self.o.as_mut() {
                    o.block.position[usize::from(n)] = f32::from_bits(value);
                }
            }
            // and are the scene creature's; what the handler reads of them after its own calls is what
            // those calls set (the scene's animator runs them once the record is applied).
            (Base::Creature, Field::CurrentAnimation) => self.showing.current = value as u16,
            (Base::Creature, Field::LoopingAnimation) => self.showing.looping = value as u16,
            (Base::Creature, _) => {
                if let Some(o) = self.o.as_mut() {
                    o.fields.insert(offset, value);
                }
            }
            (base, _) => {
                self.b.other.insert((base, offset), value);
                if matches!(field, Field::HitPoints(_)) {
                    self.b.hit_points_sent = true;
                }
            }
        }
    }
}

impl UpdateHost for Host<'_> {
    fn find_creature(&mut self, _id: u32) -> bool {
        self.o.is_some()
    }

    fn load(&mut self, field: Field) -> u32 {
        let (base, offset, width) = field.at();
        let Some(o) = self.o.as_ref() else { return 0 };
        let value = match (base, field) {
            (_, Field::PerceptionCount) => self.b.perception.len() as u32,
            (_, Field::PerceptionId(i)) => self.b.perception.get(usize::from(i)).map_or(0, |e| e.0),
            (_, Field::PerceptionBits(i)) => self.b.perception.get(usize::from(i)).map_or(0, |e| u32::from(e.1)),
            (_, Field::PartyStatusPointer) => u32::from(self.b.party_status),
            (_, Field::PropertyPointer) => u32::from(o.instance.is_some()),
            (Base::Creature, Field::Id) => o.block.id,
            (Base::Creature, Field::ZSource) => o.block.area,
            (Base::Creature, Field::Position(n)) => o.block.position[usize::from(n)].to_bits(),
            (Base::Creature, Field::CurrentAnimation) => u32::from(self.showing.current),
            (Base::Creature, Field::LoopingAnimation) => u32::from(self.showing.looping),
            (Base::Creature, Field::PathPoints) => self.b.path.len() as u32,
            (Base::Creature, _) => o.fields.get(&offset).copied().unwrap_or(0),
            (base, _) => self.b.other.get(&(base, offset)).copied().unwrap_or(0),
        };
        masked(value, width)
    }

    fn step(&mut self, step: Step) {
        match &step {
            Step::Set { field, value } => self.store(*field, *value),
            Step::SetText { field, text } => {
                self.b.texts.insert(*field, text.clone());
            }
            Step::SetLocText { field, loc } => {
                let text = match loc {
                    tsl_net::loc::LocWire::Text(t) => t.clone(),
                    _ => Vec::new(),
                };
                self.b.texts.insert(*field, text);
            }
            Step::SetPosition(p) => {
                if let Some(o) = self.o.as_mut() {
                    o.block.position = p.map(f32::from_bits);
                }
            }
            Step::SetOrientation(v) => {
                if let Some(o) = self.o.as_mut() {
                    crate::client_doors::set_orientation(&mut o.block, v.map(f32::from_bits));
                }
            }
            Step::SetLoopingAnimation(a) => {
                if self.table.looping(*a, &self.showing.set) {
                    self.showing.looping = *a;
                }
            }
            // SetAnimation: what the handler reads after it is the animation asked for.
            Step::PlayAnimation(a) => self.showing.current = *a,
            // : the path emptied.
            Step::ClearPath => self.b.path.clear(),
            Step::EvaluateNewWayPoints { points, .. } => self.b.path = points.clone(),
            Step::MarkMoved => {
                if let Some(o) = self.o.as_mut() {
                    o.fields.insert(0x1f0, 0x200);
                }
            }
            Step::NewPartyStatus => self.b.party_status = true,
            Step::PerceptionBits { index, bits } => {
                if let Some(e) = self.b.perception.get_mut(usize::from(*index)) {
                    e.1 = (e.1 & !0x13) | bits;
                }
            }
            Step::PerceptionClear => self.b.perception.clear(),
            Step::PerceptionAdd { id, bits } => self.b.perception.push((*id, bits & 0x13)),
            Step::SetAlignment(a) => {
                self.b.other.insert((Base::Stats, 0x80), (*a as i16).clamp(0, 100) as u16 as u32);
            }
            Step::SetAlignment2(a) => {
                self.b.other.insert((Base::Stats, 0x82), (*a as i16).clamp(-1, 100) as u16 as u32);
            }
            Step::AppearanceFlag(v) => {
                self.b.other.insert((Base::Property, 0xcc), *v);
            }
            // CSWCCreature::SetStealthState: writes (Field::Detect(1)) = state
            // so repeated 0x40/0x20000 updates with the same stealth state are no-ops.
            Step::SetStealthState { state, .. } => {
                self.store(Field::Detect(1), *state);
            }
            _ => {}
        }
        self.steps.push(step);
    }

    fn test(&mut self, test: Test, animation: u16) -> u32 {
        let set = &self.showing.set;
        u32::from(match test {
            Test::Stationary => self.table.stationary(animation, set),
            Test::Looping => self.table.looping(animation, set),
            Test::FireAndForget => self.table.fire_and_forget(animation, set),
        })
    }

    fn player_creature_id(&mut self) -> u32 {
        self.player_raw.unwrap_or(INVALID)
    }

    fn player_creature(&mut self) -> Option<u32> {
        self.player_raw
    }

    /// The creature's dispatch table : the last point of its path (none without one).
    fn path_end(&mut self) -> Option<[u32; 3]> {
        self.b.path.last().copied()
    }

    /// HandleServerToPlayerUpdateVisualEffects: the looping visuals the 0x8 bit lists. The viewer's effects
    /// come from tsl-sim's own requests for the same delta (`Visuals::sent_by_update`, rc-sim-update-fields), so the
    /// list is counted here and the handler goes on.
    fn visual_effects(&mut self, _creature: bool, _delta: &[(u8, Vfx)]) -> bool {
        true
    }

    /// CSWCCreature::ComputeZValue: the vector's z set to the height
    /// of the walkmesh under it (ComputeHeight, the server's area: `ServerPeek::ground_height`).
    fn compute_z(&mut self, _source: u32, position: [u32; 3]) -> [u32; 3] {
        let p = position.map(f32::from_bits);
        let z = self.peek.ground_height([p[0], p[1], 0.0]).unwrap_or(0.0);
        [position[0], position[1], z.to_bits()]
    }

    /// GetPlayerByGameObjectID: in single player the one player's game object is the player creature.
    fn is_player(&mut self, id: u32) -> bool {
        self.player_raw.is_some_and(|p| p & ID_MASK == id & ID_MASK)
    }

    /// GetEquippedItemID: the item the 'P' record put in the slot (client_appearance.rs).
    fn equipped_item(&mut self, slot: u32) -> u32 {
        self.equipped.get(&slot).copied().unwrap_or(INVALID)
    }

    fn item_known(&mut self, id: u32) -> bool {
        id != INVALID && self.items.contains_key(&(id & ID_MASK))
    }

    fn party_member(&mut self, id: u32) -> bool {
        self.party.contains(&(id & ID_MASK))
    }

    fn party_size(&mut self) -> i32 {
        self.party.len() as i32
    }

    /// The client options' : the viewer has no camera option 5 (its `ServerView::camera_leader` is never set).
    fn camera_option(&mut self) -> u8 {
        0
    }

    /// on the appearance block: RUNDIST x 1000 x 0.37 (creature_motion.rs's reading of it), 0 without
    /// a row.
    fn appearance_size(&mut self) -> f64 {
        self.appearance.unwrap_or(0.0)
    }

    /// The model's parts (0xff the body, 0xfe the head): the body the scene draws.
    fn slot_object(&mut self, slot: u32) -> bool {
        slot == 0xff && self.o.as_ref().is_some_and(|o| o.instance.is_some())
    }

    fn slot_object_area(&mut self, _slot: u32) -> u32 {
        self.o.as_ref().map_or(0, |o| o.block.area)
    }

    /// The client's module and its one area (`render_client::AREA`): is not held, so the 0x2000 bit's key test
    /// never matches (the bit has no block in the writer: rc-sim-update-fields).
    fn module_area(&mut self) -> Option<(u32, u32)> {
        self.module.then_some((u32::MAX, crate::render_client::AREA))
    }

    fn not_app_object(&mut self, _id: u32) -> bool {
        true
    }
}

/// value for an appearance.2da row: RUNDIST (a float) x 1000 stored as a float, x 0.37 (the float
/// widened) left in return value.
fn appearance_size(t: &tsl_formats::twoda::TwoDA, row: u16) -> Option<f64> {
    let rundist: f32 = t.get(usize::from(row), "rundist")?.trim().parse().ok()?;
    let v = (f64::from(rundist) * 1000.0) as f32;
    Some(f64::from(v) * f64::from(0.37f32))
}

/// A creature's 'U' record: the standalone handler over the client's creature, then what it asked of the scene.
pub(crate) fn apply(c: &mut RenderClient, u: &UpdateObject, io: &mut ClientIo) -> Applied {
    let key = u.id.raw() & ID_MASK;
    *c.updates.tally.masks.entry(u.mask).or_default() += 1;
    let held = c.objects.get(&key).filter(|o| o.kind == Kind::Creature).cloned();
    let mut prev_stealth = held.as_ref().and_then(|o| o.fields.get(&0x19c).copied()).unwrap_or(0);
    let prev_facing = held.as_ref().map(|o| [
        o.fields.get(&0x1d8).copied().unwrap_or(0),
        o.fields.get(&0x1dc).copied().unwrap_or(0),
        o.fields.get(&0x1e0).copied().unwrap_or(0),
    ]);
    let instance = held.as_ref().and_then(|o| o.instance);
    let table = io.scene.anim_table.clone();
    let showing = instance
        .and_then(|i| io.scene.instances.get(i))
        .and_then(|inst| inst.client.as_ref())
        .map_or(Showing { current: crate::creature_ai::PAUSE, looping: crate::creature_ai::PAUSE, set: AnimSet::default() }, |cc| Showing {
            current: cc.anim.current,
            looping: cc.anim.looping,
            set: cc.anim.set,
        });
    let row = c.appearance_row(key);
    let appearance = row.and_then(|r| c.tables.appearance.as_deref().and_then(|t| appearance_size(t, r)));
    let equipped = c.looks.get(&key).map(|l| l.equipped.clone()).unwrap_or_default();
    let was_held = held.is_some();
    let mut host = Host {
        o: held,
        b: c.updates.blocks.get(&key).cloned().unwrap_or_default(),
        showing,
        table: &table,
        player_raw: c.player_creature_raw(),
        module: c.module,
        party: &c.updates.party,
        equipped,
        items: &c.items,
        appearance,
        peek: io.peek,
        steps: Vec::new(),
    };
    let answer = creature_apply::apply_update(u, &mut host);
    let Host { o, b, steps, .. } = host;
    let tag = o.as_ref().map(|o| o.tag.clone()).filter(|t| !t.is_empty()).or_else(|| io.peek.log_tag(key)).unwrap_or_default();
    if let Err(d) = answer {
        let why = match d {
            Decline::Left(w) | Decline::Refused(w) => w.to_string(),
        };
        *c.updates.tally.declined.entry(why.clone()).or_default() += 1;
        c.log.push(format!("ui: client: U creature {key:#x} \"{tag}\" mask {:#x} declined: {why}", u.mask));
        return Err(d);
    }
    let Some(o) = o else {
        // GetCreatureByGameObjectID found none: the handler read the record and wrote nothing.
        c.updates.tally.not_held += 1;
        c.log.push(format!("ui: client: U creature {key:#x} \"{tag}\" mask {:#x}: the client does not have it (the handler reads the record, writes nothing)", u.mask));
        return Ok(());
    };
    debug_assert!(was_held);
    let mut b = b;
    b.records += 1;
    let driven = c.player_creature() == Some(key);
    let mut said: Vec<String> = Vec::new();
    let mut orientation_snapped = false;
    for step in steps {
        if matches!(step, Step::SetOrientation(_)) {
            orientation_snapped = true;
        }
        scene_step(c, key, instance, driven, step, &mut prev_stealth, io, &mut said);
    }
    // Sync server orientation updates for standing
    // non-driven creatures when the server actually changed their facing (e.g. `SetFacing` /
    // `SetFacingPoint` / `JumpToLocation` < 6 m), matching CSWCCreature::AIUpdate turning to.
    if u.mask & 2 != 0 && !driven && !orientation_snapped {
        let new_facing = [
            o.fields.get(&0x1d8).copied().unwrap_or(0),
            o.fields.get(&0x1dc).copied().unwrap_or(0),
            o.fields.get(&0x1e0).copied().unwrap_or(0),
        ];
        let v = new_facing.map(f32::from_bits);
        if prev_facing.is_some_and(|pf| pf != new_facing)
            && (v[0] != 0.0 || v[1] != 0.0)
            && v[0].is_finite()
            && v[1].is_finite()
            && let Some(i) = instance
        {
            if b.path.is_empty() {
                io.scene.snap_creature_facing(i, v);
            } else {
                let n = tsl_world::object::normalize(v);
                io.scene.with_client(i, |cc, _, _| {
                    cc.facing = Some(n);
                    if let Some(m) = cc.mover.as_mut() {
                        m.facing = glam::Vec2::new(n[0], n[1]);
                    }
                });
            }
            c.updates.tally.faced += 1;
        }
    }
    c.objects.insert(key, o);
    c.updates.blocks.insert(key, b);
    c.updates.tally.applied += 1;
    if !said.is_empty() {
        c.log.push(format!("ui: client: U creature {key:#x} \"{tag}\" mask {:#x}: {}", u.mask, said.join("; ")));
    }
    Ok(())
}

/// One step of an applied record on the scene (the stores are in the copy already).
fn scene_step(c: &mut RenderClient, key: u32, instance: Option<usize>, driven: bool, step: Step, prev_stealth: &mut u32, io: &mut ClientIo, said: &mut Vec<String>) {
    if let Step::AttackAnimation { animation, attacks } = &step {
        attack_round(c, key, instance, *animation, attacks, io, said);
        return;
    }
    let t = &mut c.updates.tally;
    match step {
        Step::SetPosition(p) => {
            let at = p.map(f32::from_bits);
            match instance {
                Some(_) if driven => {
                    t.placed_driven += 1;
                    said.push(format!("SetPosition ({:.2}, {:.2}, {:.2}) of the driven creature: --play places it", at[0], at[1], at[2]));
                }
                Some(i) => {
                    t.placed += 1;
                    let facing = io.scene.instances.get(i).and_then(|inst| inst.client.as_ref()).and_then(|cc| cc.mover.map(|m| m.angle()).or(cc.facing.map(|f| f[1].atan2(f[0]))));
                    let facing = facing.unwrap_or_else(|| io.scene.instances[i].placed.facing + std::f32::consts::FRAC_PI_2);
                    let v = glam::Vec3::from(at);
                    io.scene.set_transform(i, v, facing - std::f32::consts::FRAC_PI_2);
                    if let Some(m) = io.scene.instances.get_mut(i).and_then(|inst| inst.client.as_mut()).and_then(|cc| cc.mover.as_mut()) {
                        m.last = Some(v);
                    }
                    said.push(format!("SetPosition ({:.2}, {:.2}, {:.2})", at[0], at[1], at[2]));
                }
                None => t.count("SetPosition (no body)"),
            }
        }
        Step::SetOrientation(v) => {
            let n = tsl_world::object::normalize(v.map(f32::from_bits));
            let applied = instance.and_then(|i| {
                let immediate = io.scene.with_client(i, |cc, _, _| {
                    cc.facing = Some(n);
                    let no_mover = cc.mover.is_none();
                    if let Some(m) = cc.mover.as_mut() {
                        m.facing = glam::Vec2::new(n[0], n[1]);
                    }
                    no_mover || cc.anim.server.is_some_and(|s| s.dead || s.down())
                })?;
                if immediate {
                    let pos = io.scene.instances[i].base.w_axis.truncate();
                    let yaw = if n[0] == 0.0 && n[1] == 0.0 { 0.0 } else { n[1].atan2(n[0]) - std::f32::consts::FRAC_PI_2 };
                    io.scene.set_transform(i, pos, yaw);
                }
                Some(())
            });
            match applied {
                Some(()) => t.faced += 1,
                None => t.count("SetOrientation (no body)"),
            }
        }
        Step::PlayAnimation(a) => {
            // CSWCObject::SetAnimation through the creature's dispatch table : the animator's, which keeps the
            // record's number as the server's last (the per-frame drive then has nothing to sync).
            let played = instance.and_then(|i| io.scene.with_client(i, |cc, base, table| {
                cc.server = Some(a);
                cc.anim.set_animation(a, false, base, table)
            }));
            match played {
                Some(took) => {
                    t.animated += 1;
                    said.push(format!("SetAnimation {a:#x}{}", if took { "" } else { " (the animator refused it)" }));
                }
                None => t.count("SetAnimation (no body)"),
            }
        }
        Step::SetLoopingAnimation(a) => {
            let set = instance.and_then(|i| io.scene.with_client(i, |cc, _, table| {
                if table.looping(a, &cc.anim.set) {
                    cc.anim.looping = a;
                }
            }));
            match set {
                Some(()) => t.looped += 1,
                None => t.count("SetLoopingAnimation (no body)"),
            }
        }
        Step::AttackAnimation { .. } => {}
        Step::SetCombatState(s) => match instance {
            Some(i) => {
                t.combat_states += 1;
                io.scene.client_combat(i, s != 0);
            }
            None => t.count("SetCombatState (no body)"),
        },
        Step::Set { field, .. } => t.count(match field {
            Field::Speed => "the animation speed",
            Field::PathByte => "the path BYTE",
            Field::PathActive | Field::PathSpeed => "the path's and",
            Field::Facing(_) | Field::FacingWalking(_) => "the facings and",
            Field::Target(_) => "the target",
            Field::PlaceAtOnce => "internal",
            Field::Action | Field::ActionObject => "the action and",
            Field::StateFlags | Field::StateByte | Field::Activity | Field::StateObject | Field::Standing => "the AI state (0x40)",
            Field::Floats(_) | Field::AppearanceHeight => "the speeds and height (0x100)",
            Field::HitPoints(_) => "the hit points (0x400)",
            Field::ForcePoints(_) => "the Force points (0x80000)",
            Field::DamageLevel => "the damage level (0x800)",
            Field::Detect(_) => "the detect fields (0x20000)",
            Field::Party(_) | Field::PartyCommander => "the party status (0x4000)",
            _ => "another store",
        }),
        Step::EvaluateNewWayPoints { .. } => t.count("EvaluateNewWayPoints"),
        Step::ClearPath => t.count("the path emptied"),
        Step::MarkMoved => t.count("the slide's 512 ms"),
        Step::SetZ(_) => t.count("dispatch table (the height under it)"),
        Step::LockOrientation { .. } => t.count("SetLockOrientationToObject"),
        Step::TargetAnimation { .. } => t.count("a target animation's attack data (a cast: not drawn from the 'U')"),
        Step::Feedback { .. } => t.count("AddFeedbackMessage"),
        Step::StealthSound { position } => {
            crate::sound_calls::push(crate::sound_calls::Call::OneShot {
                sound: "sdr_invisible".into(),
                at: position.map(f32::from_bits),
                group: 13,
                pitch: 0.0,
            });
        }
        Step::SetStealthState { state, flag } => {
            // CSWCCreature::SetStealthState: only act on real 0 <-> 1 transitions
            // repeated 0 -> 0 or 1 -> 1 updates must be complete no-ops (no de-stealth 8001 burst).
            let was_on = *prev_stealth != 0;
            let on = state != 0;
            *prev_stealth = state;
            if on != was_on
                && let Some(i) = instance
            {
                let size = c.appearance_row(key).and_then(|r| io.scene.vfx_size_category(u32::from(r)));
                io.scene.set_stealth_visual(i, on, !on && flag == 0, size);
            }
        }
        Step::HitcheckIgnore { .. } => t.count("the hit-check ignore list"),
        Step::ComputeWeaponOverlays => t.count("ComputeWeaponOverlays"),
        Step::PowerItem { .. } => t.count("PowerItem"),
        Step::PartyNotice => t.count("internal"),
        Step::CombatCamera => t.count("the combat camera"),
        Step::InGameGui => t.count("GetInGameGui"),
        Step::AppearanceFlag(_) => t.count("internal"),
        Step::SlotForcePoints { .. } => t.count("the parts' Force points"),
        Step::NewPartyStatus => t.count("a party status made"),
        Step::PerceptionBits { .. } | Step::PerceptionClear | Step::PerceptionAdd { .. } => t.count("the perception list (0x8000)"),
        Step::UpdateRelativePerception { .. } => t.count("UpdateRelativePerception"),
        Step::SetAlignment(_) | Step::SetAlignment2(_) | Step::SlotColour { .. } => t.count("the alignment and its colour (0x1000)"),
        Step::SetClass { .. } | Step::SetClassLevel { .. } | Step::SetText { .. } => t.count("the sheet (0x1000)"),
        Step::SetLocText { .. } => t.count("the commander's name (0x4000)"),
        Step::PortraitId(_) | Step::PortraitRow(_) | Step::CustomPortrait { .. } => t.count("the portrait (0x20)"),
        Step::JoinArea { .. } => t.count("dispatch table (joins the area)"),
    }
}

/// dispatch table with the attack data: the round's swings on the attacker's scene creature.
fn attack_round(c: &mut RenderClient, key: u32, instance: Option<usize>, animation: u16, attacks: &[AttackBlock], io: &mut ClientIo, said: &mut Vec<String>) {
    let Some(i) = instance else {
        c.updates.tally.count("an attack round (no body)");
        return;
    };
    let row = match c.updates.attack_rows.get(&key) {
        Some(&(r, _)) if r > 0 => r,
        _ => {
            // Fall back to picking an attack animation row from the creature's client anim table
            // so swings and defender dodge/parry reactions are never silently dropped (R2-28).
            let picked = io.scene.instances.get(i).and_then(|inst| {
                let cc = inst.client.as_ref()?;
                let r = crate::client_anim::server_to_client(animation, &cc.anim.set);
                (r > 0).then_some(r)
            });
            match picked {
                Some(r) => r,
                None => {
                    c.updates.tally.rounds_without_row += 1;
                    said.push(format!("attack round {animation:#x} of {} attacks: no row the server's pick asked of the client creature (nothing played)", attacks.len()));
                    return;
                }
            }
        }
    };
    let data: Vec<crate::combat_fx::AttackData> = attacks
        .iter()
        .map(|a| crate::combat_fx::AttackData::from_update(a.attacker & ID_MASK, a.target & ID_MASK, a.w1a, a.w1c, a.w08, a.b0c, a.w1e, a.damage, a.b20, a.b24, a.b28))
        .collect();
    let rows: HashMap<u32, u16> = c.objects.keys().filter_map(|&id| c.appearance_row(id).map(|r| (id, r))).collect();
    let instances: HashMap<u32, usize> = c.objects.values().filter_map(|o| o.instance.map(|i| (o.id, i))).collect();
    let appearance_of = |id: u32| rows.get(&(id & ID_MASK)).map(|&r| usize::from(r));
    let instance_of = |id: u32| instances.get(&(id & ID_MASK)).copied();
    io.scene.client_attack_round(i, animation, row, &data, &appearance_of, &instance_of);
    c.updates.tally.rounds += 1;
    let targets: Vec<String> = data.iter().map(|d| format!("{:#x}", d.target)).collect();
    said.push(format!("attack round {animation:#x} row {row}: {} attacks on {}", data.len(), targets.join(", ")));
}

/// Whether the record's animation is one that brings its attacks (for the viewer's per-frame drive, which leaves
/// those to the 'U').
pub fn brings_attacks(animation: u16) -> bool {
    ATTACKS.contains(&animation)
}

#[cfg(test)]
mod stealth_state_tests {
    use super::*;
    use crate::render_client::{ClientObject, Kind};
    use tsl_net::ids::ClientId;
    use tsl_net::update::CreatureFields;

    struct NoPeek;
    impl crate::server_peek::ServerPeek for NoPeek {
        fn creature_to_dress(&self, _: u32) -> Option<tsl_world::Creature> { None }
        fn server_creature(&self, _: u32) -> bool { false }
        fn door_tint(&self, _: u32) -> Option<(u8, u32)> { None }
        fn placeable_tint(&self, _: u32) -> Option<(u8, u32)> { None }
        fn server_placeable(&self, _: u32) -> Option<tsl_net::client::object_host::ServerPlaceable> { None }
        fn log_tag(&self, _: u32) -> Option<String> { None }
    }

    fn run_0x40(o: &mut ClientObject, b: &mut CreatureBlock, b511: u8) -> (bool, bool, bool) {
        let prev = o.fields.get(&0x19c).copied().unwrap_or(0);
        let u = UpdateObject {
            object_type: 5,
            id: ClientId(o.id),
            mask: 0x40,
            creature: CreatureFields { b511, ..Default::default() },
            ..Default::default()
        };
        let table = AnimTable::default();
        let items = HashMap::new();
        let equipped = BTreeMap::new();
        let peek = NoPeek;
        let mut host = Host {
            o: Some(o.clone()),
            b: b.clone(),
            showing: Showing { current: 0, looping: 0, set: AnimSet::default() },
            table: &table,
            player_raw: Some(o.id),
            module: true,
            party: &[],
            equipped,
            items: &items,
            appearance: None,
            peek: &peek,
            steps: Vec::new(),
        };
        creature_apply::apply_update(&u, &mut host).unwrap();
        let Host { o: next_o, b: next_b, steps, .. } = host;
        *o = next_o.unwrap();
        *b = next_b;
        let sound = steps.iter().any(|s| matches!(s, Step::StealthSound { .. }));
        let mut p = prev;
        let mut entered = false;
        let mut exited = false;
        for step in steps {
            if let Step::SetStealthState { state, .. } = step {
                let was_on = p != 0;
                let on = state != 0;
                p = state;
                if on && !was_on {
                    entered = true;
                } else if !on && was_on {
                    exited = true;
                }
            }
        }
        (sound, entered, exited)
    }

    #[test]
    fn repeated_0x40_updates_do_not_spam_destealth_or_stealth_sound() {
        let mut o = ClientObject::new(0x10, Kind::Creature);
        o.block.id = 0x10;
        o.instance = Some(0);
        let mut b = CreatureBlock::default();
        // Initial and repeated non-stealthed 0x40 updates: complete no-op (no 8001 burst, no sound).
        assert_eq!(run_0x40(&mut o, &mut b, 0), (false, false, false));
        assert_eq!(run_0x40(&mut o, &mut b, 0), (false, false, false));
        assert_eq!(o.fields.get(&0x19c).copied(), Some(0));

        // 0 -> 1: enters stealth once and plays sound once.
        assert_eq!(run_0x40(&mut o, &mut b, 1), (true, true, false));
        assert_eq!(o.fields.get(&0x19c).copied(), Some(1));

        // Repeated 1 -> 1 while stealthed: no-op (no duplicate sound or transition).
        assert_eq!(run_0x40(&mut o, &mut b, 1), (false, false, false));

        // 1 -> 0: exits stealth once (8001 burst + sound once).
        assert_eq!(run_0x40(&mut o, &mut b, 0), (true, false, true));
        assert_eq!(o.fields.get(&0x19c).copied(), Some(0));

        // Subsequent 0 -> 0: complete no-op.
        assert_eq!(run_0x40(&mut o, &mut b, 0), (false, false, false));
    }
}
