//! The render client: redemption as the client of the simulation's server, fed by the server's own messages as the
//! game's client is even in single player.
//!
//! A frame the server wrote (`tsl_sim::client_link::Link`, delivered by the client's pump) is decoded by tsl-net
//! (`decode_with`, with this client as the [`ClientView`]) and every record is applied (`Decoded::apply_all`: the
//! game's loop ignores its handlers' answers, so a record the client declines never stops the frame). Each
//! record is applied by one of two rules:
//!
//! ** is the fade lock** (design open point 4, confirmed from client_object.rs's standalone SetDesiredFadeState and
//! SetFadeState, which return at once while it is 1): it does not mean "remove when the fade ends". The 'D' handlers
//! set it after asking for the fade-out (so the fade runs on, FadeObject does not look at it, and nothing fades the
//! object back in but an 'A', which clears it first); removal is FadeObject's answer.
//!
//! What the client reads of the server directly, where the game's handlers do, is a [`ServerPeek`]. The viewer's
//! control follows the 5/2 through the `control` callback of [`ClientIo`].
//!
//! Log lines start `ui: client:` (one per object added, deleted, removed, faded out or in, per control handed over
//! per module unload, per record declined the first time for its kind and reason; the tallies every 10 s of game time
//! and at exit, `ui: client: A n, D n, declined n` and `ui: client: declined 'K' xN`, which tools/playthrough.py reads).

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use tsl_formats::twoda::TwoDA;
use tsl_net::client::consume::BaseItemShape;
use tsl_net::client::creature_apply::{self, CreatureAdd, CreatureDelete, LifeField, LifeHost, LifeStep, Module};
use tsl_net::client::door_apply::{self, DoorAdd, DoorDelete, LocText};
use tsl_net::client::object_host::{self, ModuleArea, ObjStep, ObjectHost as NetObjectHost, ServerPlaceable};
use tsl_net::client::placeable_apply::{self, PlaceableAdd, PlaceableDelete};
use tsl_net::client::world::{Applied, BnxApply, ClientWorld, Deletion, FeedbackApply, ItemApply, ObjectApply, PlayerApply, SessionApply, SoundApply};
use tsl_net::client::{ClientView, Decoded, decode_with};
use tsl_net::ids::ClientId;
use tsl_net::loc::LocWire;
use tsl_net::toserver::Decline;
use tsl_net::update::{CreateBody, UpdateObject};

use crate::area::ObjectKind;
use crate::client_area::AreaHost;
use crate::client_object::{self, AB_SET_ALPHA, EffectView};
use crate::resources::Resources;
use crate::scene::Scene;
use crate::server_peek::ServerPeek;

/// The key (not an exe offset) a creature's appearance row is kept under in `ClientObject::fields`, taken at its 'A'.
const APPEARANCE_ROW: u32 = 0x1_0018;

/// OBJECT_INVALID as the client keeps it.
pub const INVALID: u32 = 0x7f00_0000;
/// The id bits the client's object array keys by (bit 31, the wire's client bit, cleared).
pub const ID_MASK: u32 = 0x7fff_ffff;
/// Game milliseconds between two tally lines.
pub const TALLY_PERIOD_MS: u64 = 10_000;
/// The handle the client's module area has (the life handlers' `Module::area`, the door's and placeable's
/// `ModuleArea::area`, the objects' ): one area, the viewer's, until wave 4.
pub const AREA: u32 = 1;
/// A record's kind byte for a 5/2 and a 3/8 in the verdicts (`Decoded::apply_all` gives the minor).
pub const OBJECT_CONTROL: u8 = 2;
pub const UNLOAD_MODULE: u8 = 8;

/// What a client object is (the CGameObject type byte: 5, 6, 7, 10, 9). Wave 3 adds the item on the ground, the
/// trigger and (held, not drawn) the area of effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Creature,
    Door,
    Placeable,
    Item,
    Trigger,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Creature => "creature",
            Kind::Door => "door",
            Kind::Placeable => "placeable",
            Kind::Item => "item",
            Kind::Trigger => "trigger",
        }
    }

    /// The type byte (CGameObject +8).
    pub fn type_byte(self) -> u8 {
        match self {
            Kind::Creature => 5,
            Kind::Door => 10,
            Kind::Placeable => 9,
            Kind::Item => 6,
            Kind::Trigger => 7,
        }
    }

    /// The scene's kind of the object's instance; None for a trigger, which the scene does not draw, and for an item an
    /// 'A' makes, which has no model (client_item.rs).
    pub(crate) fn scene_kind(self) -> Option<ObjectKind> {
        match self {
            Kind::Creature => Some(ObjectKind::Creature),
            Kind::Door => Some(ObjectKind::Door),
            Kind::Placeable => Some(ObjectKind::Placeable),
            Kind::Item | Kind::Trigger => None,
        }
    }
}

/// One object of the client's game object array.
#[derive(Clone, Debug)]
pub struct ClientObject {
    /// The id (server form: bit 31 clear).
    pub id: u32,
    pub kind: Kind,
    /// The scene instance it is drawn by (its body), None while it has none (a creature the server gave no look for,
    /// a model that did not load).
    pub instance: Option<usize>,
    pub block: client_object::ClientObject,
    /// The handlers' other stores by the game's offset (a DWORD each; a BYTE store widened), and the CExoStrings they
    /// set.
    pub fields: BTreeMap<u32, u32>,
    pub texts: BTreeMap<u32, Vec<u8>>,
    /// A creature's in-party flag.
    pub in_party: u32,
    /// The model the door's or placeable's 'A' loaded, its tint (the `Tint` step's floats'
    /// bits) and a door's open state.
    pub model: String,
    pub tint: Option<[u32; 3]>,
    pub open_state: Option<u32>,
    /// The instances the client hid while the object's alpha was 0 (shown again if it fades back in).
    pub hid: Vec<usize>,
    /// The tag, for the log lines (`ServerPeek::log_tag`).
    pub tag: String,
    /// The animation the 'A' handler's last step set: taken
    /// by `RenderClient::thing_arrived` once the object has an instance.
    pub animated: Option<u16>,
    /// A trigger's polygon, kept for the mines and
    /// traps (trigger_client.rs); the scene draws none of it.
    pub vertices: Vec<[u32; 3]>,
}

impl ClientObject {
    pub(crate) fn new(id: u32, kind: Kind) -> ClientObject {
        let dirty = client_object::ClientObject::from_bytes(&[0; 0xfc]);
        ClientObject {
            id,
            kind,
            instance: None,
            block: client_object::ClientObject::construct(dirty, kind.type_byte(), 0, 0),
            fields: BTreeMap::new(),
            texts: BTreeMap::new(),
            in_party: 0,
            model: String::new(),
            tint: None,
            open_state: None,
            hid: Vec::new(),
            tag: String::new(),
            animated: None,
            vertices: Vec::new(),
        }
    }

    /// Drawn: an instance the client has not hidden.
    pub fn drawn(&self) -> bool {
        self.instance.is_some() && self.hid.is_empty()
    }
}

/// The area the client's module holds (the life handlers' `GetModule` and its area): until wave 4 makes the
/// client's module and area by message, the viewer's own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AreaInfo {
    /// The module's name (for the log).
    pub module: String,
}

/// A 5/2 the client applied: the creature the player now controls, as the viewer's control entry needs
/// it (rc-render-client-wiring connects it to `Play::take_control`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Control {
    /// The server id of the controlled creature, or OBJECT_INVALID.
    pub id: u32,
    /// The creature's body instance, if the client draws it.
    pub instance: Option<usize>,
    /// `CSWCModule::SetCameraFollow(id, 1)` (0x7f3770) was asked for: the camera follows it.
    pub camera_follow: bool,
    /// The handler's answer (1: the creature was found with a module).
    pub applied: bool,
}

/// What the client works on while it applies a frame or runs a frame of its objects: the scene, the server's direct
/// reads, and the viewer's control entry.
pub struct ClientIo<'a> {
    pub scene: &'a mut Scene,
    pub peek: &'a dyn ServerPeek,
    pub control: &'a mut dyn FnMut(&Control),
}

/// Counts of what the client did with the records and steps it met.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    /// Records applied, by kind byte ('A', 'D', 'U', 'W', 2 for a 5/2, 8 for a 3/8).
    pub applied: BTreeMap<u8, u64>,
    /// Records declined, by kind byte and reason.
    pub declined: BTreeMap<(u8, String), u64>,
    /// 'U' bits declined (every bit of a creature's record; a non-creature's are all applied since wave 3), by object
    /// type and bits.
    pub declined_bits: BTreeMap<(u8, u32), u64>,
    /// Steps of the standalone handlers, and calls of the hosts, with no effect on the scene yet, by name.
    pub counted: BTreeMap<&'static str, u64>,
    /// Instances the client hid for good (objects removed), objects it made, objects removed.
    pub hidden: u64,
    pub made: u64,
    pub removed: u64,
    /// Frames applied and frames the decoder could not read.
    pub frames: u64,
    pub frames_not_decoded: u64,
    /// 'A' records met while the client had no module (a 3/8 and no `set_area` after it): each one logged.
    pub refused_no_module: u64,
}

impl Tally {
    fn count(&mut self, what: &'static str) {
        *self.counted.entry(what).or_default() += 1;
    }
}

/// The 2DAs the handlers read
/// taken once from the scene's resources.
#[derive(Clone, Default)]
pub(crate) struct Tables {
    loaded: bool,
    doortypes: Option<Rc<TwoDA>>,
    genericdoors: Option<Rc<TwoDA>>,
    placeables: Option<Rc<TwoDA>>,
    pub(crate) appearance: Option<Rc<TwoDA>>,
    bodybag: Option<Rc<TwoDA>>,
    pub(crate) baseitems: Option<Rc<TwoDA>>,
    /// gender.2da: the GENDER letter reads for the items an 'A' makes (client_item.rs).
    pub(crate) gender: Option<Rc<TwoDA>>,
    /// appearancesndset.2da: the 'P' handler's looping creature sound (client_appearance.rs).
    pub(crate) appearancesndset: Option<Rc<TwoDA>>,
    /// placeableobjsnds.2da: the sounds of a door's and a placeable's transitions (client_doors.rs).
    placeableobjsnds: Option<Rc<TwoDA>>,
}

impl Tables {
    fn load(res: &mut Resources) -> Tables {
        Tables {
            loaded: true,
            doortypes: res.table("doortypes"),
            genericdoors: res.table("genericdoors"),
            placeables: res.table("placeables"),
            appearance: res.table("appearance"),
            bodybag: res.table("bodybag"),
            baseitems: res.table("baseitems"),
            gender: res.table("gender"),
            appearancesndset: res.table("appearancesndset"),
            placeableobjsnds: res.table("placeableobjsnds"),
        }
    }

    /// The table at `offset` of the 2DA list (object_host's DOORTYPES, GENERICDOORS, PLACEABLES).
    fn by_offset(&self, offset: u32) -> Option<&TwoDA> {
        match offset {
            object_host::DOORTYPES => self.doortypes.as_deref(),
            object_host::GENERICDOORS => self.genericdoors.as_deref(),
            object_host::PLACEABLES => self.placeables.as_deref(),
            _ => None,
        }
    }
}

/// `C2DA::GetINTEntry`: the cell as an integer, None when it is
/// blank or not a number.
fn int_cell(t: &TwoDA, row: u32, column: &str) -> Option<i32> {
    let s = t.get(row as usize, column)?.trim();
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return i64::from_str_radix(h, 16).ok().map(|v| v as i32);
    }
    s.parse::<i64>().ok().map(|v| v as i32)
}

/// The client: its game object array and the area state its handlers keep.
pub struct RenderClient {
    pub area: AreaInfo,
    /// The client's module exists (the 3/8 deletes it, `set_area` makes the viewer's next).
    pub module: bool,
    /// `CClientExoApp::GetPlayerCreature`: the id as the 5/2 gave it (wire form), None for OBJECT_INVALID.
    player_creature_raw: Option<u32>,
    /// The game object array, by id (server form).
    pub objects: HashMap<u32, ClientObject>,
    /// The client AI list's order (`CClientAIMaster::AddObject` appends): the order [`RenderClient::frame`] runs the
    /// objects' AIUpdate in.
    pub ai_list: Vec<u32>,
    /// CSWCArea's state the creature handlers reach: the ring of four corpses, and its object list
    pub client_area: crate::client_area::ClientArea,
    pub area_objects: Vec<u32>,
    /// The last 'W' record applied: (stage, stages) as sent (the load hold waits for stage 0xe).
    pub last_trailer: Option<(u8, u8)>,
    /// The world time the client last ran its objects at (ms), for the fade machine's timer.
    pub now_ms: u64,
    pub tally: Tally,
    pub(crate) tables: Tables,
    pub(crate) log: Vec<String>,
    last_tally_ms: Option<u64>,
    /// The 'P' handler's state on each creature (client_appearance.rs, wave 2), by id (server form).
    pub looks: HashMap<u32, crate::client_appearance::CreatureLook>,
    /// The items the equipment entries made or found, by id (server form).
    pub items: HashMap<u32, crate::client_appearance::ClientItem>,
    /// CClientExoApp::GetAreaNotReadyToDisplay: the load is not over (true from the start and after a 3/8; the
    /// viewer's load hold clears it): a 'P' rebuilds its creature at once instead of queueing it.
    pub area_not_ready: bool,
    /// The client's pause flags as the viewer has them: a 'P' queues its rebuild for the next AIUpdate.
    pub paused: bool,
    /// The creatures this frame's 'A' records made, to dress by the server's creature when no 'P' gave them a body.
    pub(crate) pending_dress: Vec<u32>,
    /// The bodies built again since the viewer last asked (`take_rebuilt`).
    pub(crate) rebuilt: Vec<crate::client_appearance::Rebuilt>,
    pub appearance: crate::client_appearance::Tally,
    /// Every 'P' record applied with the state it met, when set to `Some` (the differential check's; off by default).
    pub decisions: Option<Vec<crate::client_appearance::RecordApplied>>,
    /// The doors' and placeables' animation state (client_doors.rs, wave 3).
    pub things: crate::client_doors::Things,
    /// What the items on the ground did (client_item.rs, wave 3).
    pub ground: crate::client_item::Ground,
    /// The creatures' 'U' state (client_update.rs, wave 3 step 3b): the blocks the handler fills, the attack rows, the
    /// client's party.
    pub updates: crate::client_update::Updates,
}

impl RenderClient {
    /// A client with the viewer's area as its module's and no objects.
    pub fn new(area: AreaInfo) -> RenderClient {
        RenderClient {
            area,
            module: true,
            player_creature_raw: None,
            objects: HashMap::new(),
            ai_list: Vec::new(),
            client_area: Default::default(),
            area_objects: Vec::new(),
            last_trailer: None,
            now_ms: 0,
            tally: Tally::default(),
            tables: Tables::default(),
            log: Vec::new(),
            last_tally_ms: None,
            looks: HashMap::new(),
            items: HashMap::new(),
            area_not_ready: true,
            paused: false,
            pending_dress: Vec::new(),
            rebuilt: Vec::new(),
            appearance: Default::default(),
            decisions: None,
            things: Default::default(),
            ground: Default::default(),
            updates: Default::default(),
        }
    }

    /// The viewer's next area becomes the client module's (after a 3/8, or a module change the viewer made).
    pub fn set_area(&mut self, area: AreaInfo) {
        self.log.push(format!("ui: client: module {} (the viewer's area is the client's)", area.module));
        self.area = area;
        self.module = true;
    }

    /// `CClientExoApp::GetPlayerCreature`'s id (server form), None for OBJECT_INVALID.
    pub fn player_creature(&self) -> Option<u32> {
        self.player_creature_raw.map(|id| id & ID_MASK)
    }

    /// `CClientExoApp::GetPlayerCreature`'s id as the 5/2 gave it (wire form), None for OBJECT_INVALID.
    pub(crate) fn player_creature_raw(&self) -> Option<u32> {
        self.player_creature_raw
    }

    /// The client creature's [`CreatureBlock`](crate::client_update::CreatureBlock): what its 'U' records stored.
    pub fn creature_block(&self, server_id: u32) -> Option<&crate::client_update::CreatureBlock> {
        self.updates.blocks.get(&(server_id & ID_MASK))
    }

    pub fn driven_to(&mut self, server_id: u32, position: [f32; 3], facing: f32) {
        let Some(o) = self.objects.get_mut(&(server_id & ID_MASK)) else { return };
        o.block.position = position;
        crate::client_doors::set_orientation(&mut o.block, [facing.cos(), facing.sin(), 0.0]);
        for (i, v) in position.iter().enumerate() {
            o.fields.insert(0x1e4 + 4 * i as u32, v.to_bits());
        }
    }

    /// The client creature's, once a record
    /// brought it.
    pub fn ai_state(&self, server_id: u32) -> Option<u8> {
        let key = server_id & ID_MASK;
        self.updates.blocks.get(&key).filter(|b| b.records > 0)?;
        self.objects.get(&key).and_then(|o| o.fields.get(&0x2ea)).map(|&v| v as u8)
    }

    /// One frame the server wrote, decoded with this client's view and applied record by record. The verdicts, one per
    /// record (and one for a typed 5/2 or 3/8), as `Decoded::apply_all` gives them; empty for a frame that was not
    /// decoded (counted and logged: the engine would apply the records before the one it cannot read, the typed decoder
    /// gives none of them; docs/data/render-client/1a's review of rc-client-records-decode).
    pub fn apply_frame(&mut self, frame: &[u8], io: &mut ClientIo) -> Vec<(u8, Applied)> {
        self.load_tables(io.scene);
        if frame.len() < 3 {
            self.tally.frames_not_decoded += 1;
            return Vec::new();
        }
        let decoded = decode_with(frame, &*self);
        match decoded {
            Ok(d) => self.apply_decoded(&d, io),
            Err(e) => {
                self.tally.frames_not_decoded += 1;
                if self.tally.frames_not_decoded <= 20 {
                    self.log.push(format!(
                        "ui: client: frame {}/{} ({} bytes) not decoded: {:?} after {} records (none applied)",
                        frame[1],
                        frame[2],
                        frame.len() - 3,
                        e.reason,
                        e.partial.len()
                    ));
                }
                Vec::new()
            }
        }
    }

    /// The decoded frame's records through this client (the frame's `ClientWorld`), then the scene brought in line
    /// with the objects' blocks.
    pub fn apply_decoded(&mut self, decoded: &Decoded, io: &mut ClientIo) -> Vec<(u8, Applied)> {
        self.load_tables(io.scene);
        self.tally.frames += 1;
        let verdicts = {
            let mut world = Apply { c: self, io };
            decoded.apply_all(&mut world)
        };
        for (kind, verdict) in &verdicts {
            match verdict {
                Ok(()) => *self.tally.applied.entry(*kind).or_default() += 1,
                Err(d) => {
                    let why = match d {
                        Decline::Left(w) | Decline::Refused(w) => (*w).to_string(),
                    };
                    let n = self.tally.declined.entry((*kind, why.clone())).or_default();
                    *n += 1;
                    if *n == 1 {
                        self.log.push(format!("ui: client: declined '{}': {why} (the first; counted in the tallies)", kind_name(*kind)));
                    }
                }
            }
        }
        // The creatures this frame made that no 'P' gave a body (client_appearance.rs).
        self.dress_pending(io);
        self.sync_all(io.scene);
        verdicts
    }

    /// One frame of the client's objects: each one's AIUpdate's `FadeObject` (0x7f12d0) in the AI list's order,
    /// `now_ms` the world time in milliseconds (GetWorldTime), `frame_us` the frame's span
    /// (`CWorldTimer::GetSnapshotTimeDifference`, which FadeObject divides by 1000). An object whose FadeObject answers 1
    /// leaves the client (`CClientAIList::RemoveObject`, `CGameObjectArray::Delete`, the destructor) and its instances
    /// the scene.
    pub fn frame(&mut self, now_ms: u64, frame_us: u64, io: &mut ClientIo) {
        // CSWCCreature::AIUpdate's milliseconds since its last (CSWCObject : SubtractWorldTimes of the world time and
        // the one it kept /): the client's clock since its last frame.
        let frame_ms = u32::try_from(now_ms.saturating_sub(self.now_ms)).unwrap_or(u32::MAX);
        self.now_ms = now_ms;
        let order = self.ai_list.clone();
        let player = self.player_creature();
        for id in order {
            // The creature's AIUpdate counts its queued rebuild down before FadeObject
            // (client_appearance.rs).
            if self.looks.get(&id).is_some_and(|l| l.timer != 0) {
                self.appearance_ai_update(id, frame_ms, io);
            }
            self.things_ai_update(id, frame_ms, io);
            let Some(o) = self.objects.get_mut(&id) else { continue };
            let mut h = FadeHost::new(Ctx { now_ms, player, peek: io.peek }, frame_us, o, &mut self.tally, &mut self.area_objects);
            let mut block = o.block;
            let done = block.fade_object(&mut h);
            let left = h.left_party;
            o.block = block;
            if left {
                o.in_party = 0;
            }
            if done {
                self.remove(id, "its fade ran its time (FadeObject answered 1)", io.scene);
            }
        }
        self.sync_all(io.scene);
    }

    /// The scene instance the client draws a server object by (its body), if any.
    pub fn instance_of(&self, server_id: u32) -> Option<usize> {
        self.objects.get(&(server_id & ID_MASK)).and_then(|o| o.instance)
    }

    /// The object is a corpse the client's area keeps in its ring of four (`ClientArea::record_corpse`, : a
    /// dead creature's 'D'): its server object may be gone, and the game's client draws it until the ring retires it (the
    /// fourth death after it). The census and the gap log count it as kept, not as stale.
    pub fn corpse_kept(&self, server_id: u32) -> bool {
        let key = server_id & ID_MASK;
        self.objects.contains_key(&key) && self.client_area.corpses.iter().any(|&c| c != crate::client_area::NO_CORPSE && c & ID_MASK == key)
    }

    /// The server id of the object a scene instance (a body) draws.
    pub fn object_of_instance(&self, instance: usize) -> Option<u32> {
        self.objects.values().find(|o| o.instance == Some(instance)).map(|o| o.id)
    }

    /// The objects the client holds.
    pub fn objects(&self) -> impl Iterator<Item = &ClientObject> {
        self.objects.values()
    }

    /// The lines written since the last call (`ui: client: ...`).
    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }

    /// The tally lines, when `TALLY_PERIOD_MS` of game time has passed since the last (the first at the first call).
    pub fn tally_due(&mut self, now_ms: u64) -> Vec<String> {
        if self.last_tally_ms.is_some_and(|t| now_ms.saturating_sub(t) < TALLY_PERIOD_MS) {
            return Vec::new();
        }
        self.last_tally_ms = Some(now_ms);
        self.tally_lines()
    }

    /// The tally lines now (the exit's): `ui: client: A n, D n, declined n` (tools/playthrough.py's
    /// `CLIENT_COUNTS`), `ui: client: declined 'K' xN` per kind (`CLIENT_DECLINED`), then the reasons, the 'U' bits
    /// declined, the steps counted and the objects held.
    pub fn tally_lines(&self) -> Vec<String> {
        let t = &self.tally;
        let applied = |k: u8| t.applied.get(&k).copied().unwrap_or(0);
        let declined: u64 = t.declined.values().sum();
        let mut out = vec![format!("ui: client: A {}, D {}, declined {declined}", applied(b'A'), applied(b'D'))];
        let mut by_kind: BTreeMap<u8, u64> = BTreeMap::new();
        for ((k, _), n) in &t.declined {
            *by_kind.entry(*k).or_default() += n;
        }
        for (k, n) in &by_kind {
            out.push(format!("ui: client: declined '{}' x{n}", kind_name(*k)));
        }
        for ((k, why), n) in &t.declined {
            out.push(format!("ui: client: declined '{}' x{n}: {why}", kind_name(*k)));
        }
        for ((ty, bits), n) in &t.declined_bits {
            out.push(format!("ui: client: declined 'U' bits {bits:#x} of type {ty} x{n}"));
        }
        let applied_line: Vec<String> = t.applied.iter().map(|(k, n)| format!("'{}' {n}", kind_name(*k))).collect();
        let counted: Vec<String> = t.counted.iter().map(|(k, n)| format!("{k} x{n}")).collect();
        let drawn = self.objects.values().filter(|o| o.drawn()).count();
        out.push(format!(
            "ui: client: tally: frames {} ({} not decoded); applied {}; objects held {} ({} drawn), made {}, removed {}, instances hidden {}; player creature {}",
            t.frames,
            t.frames_not_decoded,
            if applied_line.is_empty() { "none".to_string() } else { applied_line.join(", ") },
            self.objects.len(),
            drawn,
            t.made,
            t.removed,
            t.hidden,
            self.player_creature().map_or("none".to_string(), |id| format!("{id:#x}"))
        ));
        if !counted.is_empty() {
            out.push(format!("ui: client: steps and calls with no scene effect yet: {}", counted.join(", ")));
        }
        if t.refused_no_module > 0 {
            out.push(format!("ui: client: {} 'A' records met with no module (a 3/8 with no set_area after it)", t.refused_no_module));
        }
        out.extend(self.appearance.lines());
        out.extend(self.updates.lines());
        out.extend(self.things.lines());
        out.extend(self.ground.lines());
        out
    }

    fn load_tables(&mut self, scene: &mut Scene) {
        if self.tables.loaded {
            return;
        }
        match scene.own_resources() {
            Ok(mut res) => {
                self.tables = Tables::load(&mut res);
                scene.vfx.res = Some(res);
                let t = &self.tables;
                self.things.set_tables(scene.animations.as_deref(), t.doortypes.clone(), t.genericdoors.clone(), t.placeables.clone(), t.placeableobjsnds.clone());
            }
            Err(e) => {
                self.tables.loaded = true;
                self.log.push(format!("ui: client: no resources for the 2DAs the handlers read: {e}"));
            }
        }
    }

    /// Runs one of the block's functions on the object `key` of the array with the fade host (the game's calls into
    /// CSWCObject: SetArea, the visibility rule, the fade states); false when the client has no such object.
    pub(crate) fn on_block_of(&mut self, key: u32, peek: &dyn ServerPeek, f: impl FnOnce(&mut client_object::ClientObject, &mut FadeHost)) -> bool {
        let ctx = Ctx { now_ms: self.now_ms, player: self.player_creature(), peek };
        on_block(&mut self.objects, None, key, ctx, &mut self.tally, &mut self.area_objects, f)
    }

    fn tag_of(&self, id: u32, peek: &dyn ServerPeek) -> String {
        self.objects.get(&(id & ID_MASK)).map(|o| o.tag.clone()).filter(|t| !t.is_empty()).or_else(|| peek.log_tag(id & ID_MASK)).unwrap_or_default()
    }

    /// The object leaves the client: out of the array and the AI list, its instances out of the scene.
    pub(crate) fn remove(&mut self, id: u32, why: &str, scene: &mut Scene) {
        let Some(o) = self.objects.remove(&id) else { return };
        self.looks.remove(&id);
        self.things.forget(id);
        self.ai_list.retain(|&k| k != id);
        self.area_objects.retain(|&k| k != id);
        self.tally.removed += 1;
        let hidden = match o.instance {
            Some(i) => {
                let h = scene.remove_object(i, (o.kind == Kind::Creature).then_some(o.id));
                self.tally.hidden += h.len() as u64;
                format!("instance {i}, {} hidden", h.len())
            }
            None => "no instance".to_string(),
        };
        self.log.push(format!("ui: client: removed {} {:#x} \"{}\" ({hidden}): {why}", o.kind.name(), o.id, o.tag));
    }

    /// Every object's instance brought in line with its block: hidden while its alpha is 0 (or the object has no
    /// anim base), shown and given the alpha (`Scene::set_alpha`, the anim base's SetAlpha) while it is above.
    fn sync_all(&mut self, scene: &mut Scene) {
        let mut lines = Vec::new();
        for o in self.objects.values_mut() {
            let Some(i) = o.instance else { continue };
            let stealth_cloak = o.fields.get(&0x19c).copied().unwrap_or(0) != 0
                || scene.instances.get(i).is_some_and(|inst| {
                    inst.client.as_ref().is_some_and(|c| c.stealth)
                });
            let alpha = if stealth_cloak { o.block.alpha.min(0.35) } else { o.block.alpha };
            let visible = o.block.alpha > 0.0;
            if !visible && o.hid.is_empty() {
                o.hid = scene.hide_instances(i);
                if o.hid.is_empty() {
                    // Already hidden by something else: remember body AND attached parts (head, weapons) so they all reappear.
                    o.hid = scene.object_instances(i);
                }
                lines.push(format!("ui: client: faded out {} {:#x} \"{}\" (instance {i})", o.kind.name(), o.id, o.tag));
            } else if visible && !o.hid.is_empty() {
                scene.show_instances(&std::mem::take(&mut o.hid));
                lines.push(format!("ui: client: faded in {} {:#x} \"{}\" (instance {i})", o.kind.name(), o.id, o.tag));
            }
            if visible && scene.instances.get(i).is_some_and(|inst| (inst.anim_base.alpha - alpha).abs() > 1e-4) {
                scene.set_alpha(i, alpha);
                let descendants: Vec<usize> = (0..scene.instances.len())
                    .filter(|&k| k != i && scene.instances[k].attach.is_some() && scene.top_instance(k) == i)
                    .collect();
                for child in descendants {
                    scene.set_alpha(child, alpha);
                }
            }
        }
        self.log.extend(lines);
    }
}

fn kind_name(kind: u8) -> String {
    match kind {
        OBJECT_CONTROL => "5/2".to_string(),
        UNLOAD_MODULE => "3/8".to_string(),
        k if k.is_ascii_graphic() => (k as char).to_string(),
        k => format!("{k:#x}"),
    }
}

/// The decoder's view of the client: what its object array holds (the creature's and door's shapes that depend on
/// it), whether it has a module with an area, the base items (baseitems.2da: an item's 'A' shape).
impl ClientView for RenderClient {
    fn creature_known(&self, id: u32) -> Option<bool> {
        Some(self.objects.get(&(id & ID_MASK)).is_some_and(|o| o.kind == Kind::Creature))
    }
    fn door_known(&self, id: u32) -> Option<bool> {
        Some(self.objects.get(&(id & ID_MASK)).is_some_and(|o| o.kind == Kind::Door))
    }
    fn area_loaded(&self) -> Option<bool> {
        Some(self.module)
    }
    /// finds the trigger and its (the trap flag the 'A' handler stored) is set: the 'U' record's
    /// 0x10 bit reads a BOOL then. A trigger a record of this frame made is `Seen`'s.
    fn trigger_trapped(&self, id: u32) -> Option<bool> {
        Some(self.objects.get(&(id & ID_MASK)).is_some_and(|o| o.kind == Kind::Trigger && o.fields.get(&0x108).copied().unwrap_or(0) != 0))
    }
    fn base_item(&self, base: u32) -> Option<BaseItemShape> {
        let t = self.tables.baseitems.as_deref()?;
        if base as usize >= t.rows() {
            return None;
        }
        let model_type = int_cell(t, base, "modeltype").unwrap_or(0);
        let item_type = int_cell(t, base, "itemtype").unwrap_or(0);
        Some(BaseItemShape::from_columns(i64::from(model_type), i64::from(item_type)))
    }
}

// --- the fade machine's host -------------------------------------------------------------------------------------

/// What `client_object::ClientObject`'s functions ask outside the block, answered from the client: the world time
/// (the client's clock as (day 0, milliseconds)), the object's party flag, the player creature, the server
/// placeable. The anim base's SetAlpha is the scene's (`sync_all` hands the block's alpha on); the object's shadow
/// calls and the visual effects' list are counted (wave 1 has no effects list on the client).
pub(crate) struct FadeHost<'a> {
    now_ms: u64,
    frame_us: u64,
    id: u32,
    in_party: Option<u32>,
    left_party: bool,
    player: Option<u32>,
    peek: &'a dyn ServerPeek,
    tally: &'a mut Tally,
    area_objects: &'a mut Vec<u32>,
}

/// The client's state the fade host answers from: the world time, the player creature, the server.
#[derive(Clone, Copy)]
pub(crate) struct Ctx<'p> {
    now_ms: u64,
    player: Option<u32>,
    peek: &'p dyn ServerPeek,
}

impl<'a> FadeHost<'a> {
    fn new(ctx: Ctx<'a>, frame_us: u64, o: &ClientObject, tally: &'a mut Tally, area_objects: &'a mut Vec<u32>) -> FadeHost<'a> {
        FadeHost { now_ms: ctx.now_ms, frame_us, id: o.id, in_party: (o.kind == Kind::Creature).then_some(o.in_party), left_party: false, player: ctx.player, peek: ctx.peek, tally, area_objects }
    }
}

impl client_object::ObjectHost for FadeHost<'_> {
    fn world_time(&mut self) -> (u32, u32) {
        (0, self.now_ms as u32)
    }
    fn snapshot_difference(&mut self) -> u64 {
        self.frame_us
    }
    fn subtract_world_times(&mut self, later: (u32, u32), earlier: (u32, u32)) -> (u32, u32) {
        (later.0.wrapping_sub(earlier.0), later.1.wrapping_sub(earlier.1))
    }
    fn creature_in_party(&mut self) -> Option<u32> {
        self.in_party
    }
    fn leave_party(&mut self) {
        self.in_party = Some(0);
        self.left_party = true;
    }
    fn player_party_ids(&mut self) -> Option<Vec<u32>> {
        // The player creature's list (the perception list the creature 'U' 0x8000 bit fills): the client
        // holds none until wave 3 applies the creature 'U', so it is empty while there is a player creature.
        self.player.map(|_| Vec::new())
    }
    fn player_creature_id(&mut self) -> u32 {
        self.player.unwrap_or(INVALID)
    }
    fn shadows_option(&mut self) -> u8 {
        // The client options' : the viewer draws the shadows (2, all).
        2
    }
    fn effects(&mut self) -> Vec<EffectView> {
        Vec::new()
    }
    fn effect_call(&mut self, _index: usize, _function: u32, _args: &[u32]) {
        self.tally.count("fade: an effect call");
    }
    fn area_is_dark(&mut self) -> bool {
        false
    }
    fn object_call_with(&mut self, _slot: u32, _arg: u32) {
        self.tally.count("fade: object vtable call with an argument");
    }
    fn object_call(&mut self, slot: u32) {
        self.tally.count(match slot {
            client_object::VF_SHADOWS_ON => "fade: TurnOnShadows",
            client_object::VF_SHADOWS_OFF => "fade: TurnOffShadows",
            client_object::VF_SHOW_SHADOW_BLOB => "fade: ShowShadowBlob",
            client_object::VF_HIDE_SHADOW_BLOB => "fade: the base entry beside ShowShadowBlob",
            _ => "fade: another object vtable call",
        });
    }
    fn anim_call(&mut self, slot: u32, _args: &[u32]) -> u32 {
        if slot != AB_SET_ALPHA {
            self.tally.count(if slot == client_object::AB_CLOSE { "fade: anim base vtable +4 (0) after a timed fade-out" } else { "fade: another anim base call" });
        }
        0
    }
    fn anim_function(&mut self, _function: u32, _args: &[u32]) -> u32 {
        self.tally.count("fade: anim base Hilite or UnHilite");
        0
    }
    fn area_remove_object(&mut self, _area: u32, id: u32) {
        self.area_objects.retain(|&k| k != (id & ID_MASK));
    }
    fn area_add_object(&mut self, _area: u32, id: u32) {
        let id = id & ID_MASK;
        if !self.area_objects.contains(&id) {
            self.area_objects.push(id);
        }
    }
    fn server_placeable(&mut self) -> Option<(u32, u32)> {
        self.peek.server_placeable(self.id).map(|s| (s.f498, s.f49c))
    }
}

/// Runs one of the block's functions on object `id` of `objects` (or `pending`) with a [`FadeHost`].
pub(crate) fn on_block(
    objects: &mut HashMap<u32, ClientObject>,
    pending: Option<&mut ClientObject>,
    id: u32,
    ctx: Ctx,
    tally: &mut Tally,
    area_objects: &mut Vec<u32>,
    f: impl FnOnce(&mut client_object::ClientObject, &mut FadeHost),
) -> bool {
    let o = match pending {
        Some(p) if p.id == id => p,
        _ => match objects.get_mut(&id) {
            Some(o) => o,
            None => return false,
        },
    };
    let mut h = FadeHost::new(ctx, 0, o, tally, area_objects);
    let mut block = o.block;
    f(&mut block, &mut h);
    let left = h.left_party;
    o.block = block;
    if left {
        o.in_party = 0;
    }
    true
}

// --- the frame's ClientWorld ---------------------------------------------------------------------------------------

/// The client and what it works on, for one frame's records.
struct Apply<'c, 'io, 'a> {
    c: &'c mut RenderClient,
    io: &'io mut ClientIo<'a>,
}

impl Apply<'_, '_, '_> {
    /// The resources the handlers' text needs (a CExoLocString's talk table entry), taken from the scene for the
    /// handler's run and given back after it.
    fn take_res(&mut self) -> Option<Resources> {
        self.io.scene.own_resources().ok()
    }

    fn give_res(&mut self, res: Option<Resources>) {
        if let Some(res) = res {
            self.io.scene.vfx.res = Some(res);
        }
    }

    fn creature_add(&mut self, id: ClientId, body: &CreateBody) -> Applied {
        let a = CreatureAdd::from_body(id, body).ok_or(Decline::Left("a creature 'A' without a creature body"))?;
        let key = id.raw() & ID_MASK;
        let tag = self.c.tag_of(key, self.io.peek);
        let mut h = LifeIo::new(self.c, self.io.peek, key);
        let answer = creature_apply::apply_creature_add(&a, &mut h);
        let made = h.made;
        drop(h);
        match answer {
            Err(d) => return Err(d),
            Ok(false) => {
                self.c.log.push(format!("ui: client: A creature {key:#x} \"{tag}\": the object array refused it (the handler answers 0)"));
                return Ok(());
            }
            Ok(true) => {}
        }
        if !made {
            self.c.log.push(format!("ui: client: A creature {key:#x} \"{tag}\": known, faded back in ( cleared, SetDesiredFadeState(1, 0, 0, 0))"));
            return Ok(());
        }
        self.c.tally.made += 1;
        // The look comes by the 'P' record that follows in the same visit (client_appearance.rs, wave 2): CSWCCreature's
        // constructor loads no model, does at the 'P'. The creature waits for it; one no 'P' gave a body
        // when the frame is applied is dressed by the server's creature (`dress_pending`, wave 1's look).
        if let Some(c) = self.io.peek.creature_to_dress(key) {
            // The appearance row the 'D' handler reads when no 'P' came (wave 1's: the server's at the 'A').
            let row = u32::from(c.stats.appearance_type);
            self.c.objects.get_mut(&key).expect("added").fields.insert(APPEARANCE_ROW, row);
        }
        self.c.looks.insert(key, crate::client_appearance::CreatureLook::new());
        self.c.pending_dress.push(key);
        let o = self.c.objects.get_mut(&key).expect("added");
        o.tag = tag.clone();
        let p = o.block.position;
        self.c.log.push(format!("ui: client: A creature {key:#x} \"{tag}\" made at {:.2},{:.2},{:.2} (in party {}): no model until its 'P'", p[0], p[1], p[2], o.in_party));
        Ok(())
    }

    fn object_add(&mut self, kind: Kind, id: ClientId, body: &CreateBody) -> Applied {
        let key = id.raw() & ID_MASK;
        let tag = self.c.tag_of(key, self.io.peek);
        let door = DoorAdd::from_body(id, body);
        let placeable = PlaceableAdd::from_body(id, body);
        match kind {
            Kind::Door if door.is_none() => return Err(Decline::Left("a door 'A' without a door body")),
            Kind::Placeable if placeable.is_none() => return Err(Decline::Left("a placeable 'A' without a placeable body")),
            _ => {}
        }
        let res = self.take_res();
        let answer = {
            let mut h = ObjIo::new(self.c, self.io.peek, res.as_ref(), kind, key);
            let answer = match (door, placeable) {
                (Some(a), _) => door_apply::apply_door_add(&a, false, &mut h),
                (_, Some(a)) => placeable_apply::apply_placeable_add(&a, false, &mut h),
                _ => Err(Decline::Left("an 'A' without a body")),
            };
            let made = h.made;
            h.finish();
            answer.map(|ok| (ok, made))
        };
        self.give_res(res);
        let (ok, made) = answer?;
        if !ok {
            self.c.log.push(format!("ui: client: A {} {key:#x} \"{tag}\": the handler answered 0", kind.name()));
            return Ok(());
        }
        if !made {
            self.c.log.push(format!("ui: client: A {} {key:#x} \"{tag}\": known (shown again as the handler says)", kind.name()));
            let instance = self.c.objects.get(&key).and_then(|o| o.instance);
            self.c.thing_arrived(key, instance, self.io);
            return Ok(());
        }
        self.c.tally.made += 1;
        let o = self.c.objects.get_mut(&key).expect("added");
        o.tag = tag.clone();
        // Resolve the server object's authoritative `TemplateResRef` (e.g. `pr_dist_rift`,
        // `pr_holonet_kiosk`, `pr_ring_screen`, `pr_swoop_paddock`) when non-empty so dynamic
        // redeemed PBR GLB overrides match immediately at `'A'` creation instead of seeing only
        // the object's `tag` (such as `pr_rift_nar`) and falling back to carrier `plc_comppnl`.
        let template = self
            .io
            .peek
            .template_resref(key)
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| tag.clone());
        let placed = crate::client_doors::placed(kind.scene_kind().unwrap_or(ObjectKind::Placeable), key, &o.model, &o.block, o.tint, o.open_state, &template);
        let model = o.model.clone();
        match self.io.scene.add_client_object(&placed) {
            Ok(i) => {
                let o = self.c.objects.get_mut(&key).expect("added");
                o.instance = Some(i);
                o.block.anim_base = 1;
                let tinted = o.tint.map_or(String::new(), |t| format!(", tint {:?}", crate::client_doors::tint(t)));
                self.c.log.push(format!("ui: client: A {} {key:#x} \"{tag}\" model {model} -> instance {i}{tinted} (shown at its first 'U')", kind.name()));
                self.c.thing_made(kind, key, Some(i), self.io);
            }
            Err(e) => {
                self.c.log.push(format!("ui: client: A {} {key:#x} \"{tag}\" model {model} -> no instance: {e}", kind.name()));
                // The object exists without a Gob: its own state (the door's open state byte) is still kept.
                self.c.thing_made(kind, key, None, self.io);
            }
        }
        Ok(())
    }

    /// The common part of a non-creature 'U': the position and orientation here (mask 1 and 2), the rest
    /// (0x20, 0x4, 0x8) and the type's 0x10 block in client_doors.rs `common_rest`.
    fn object_update(&mut self, u: &UpdateObject) -> Applied {
        // The bits 0x40 and up are a creature's fields: and the types' own handlers test 1, 2, 4, 8, 0x10 and
        // 0x20 only, so a non-creature's 'U' leaves nothing declined (wave 1 counted the others as declined bits).
        let key = u.id.raw() & ID_MASK;
        let player = self.c.player_creature();
        let now = self.c.now_ms;
        if u.object_type == 6 {
            // An item a creature's 'P' made is in the game's array from the start (client_item.rs).
            let tag = self.io.peek.log_tag(key).unwrap_or_default();
            self.c.item_object(key, u.id.raw(), &tag);
        }
        let Some(o) = self.c.objects.get_mut(&key) else {
            // finds no object: the reads are made and nothing is written.
            self.c.tally.count("'U' for an object the client does not have");
            return Ok(());
        };
        if o.kind == Kind::Item {
            let position = (u.mask & 1 != 0).then(|| u.position.map(f32::from_bits));
            let orientation = (u.mask & 2 != 0).then(|| u.orientation.map(f32::from_bits));
            self.c.item_u_place(key, position, orientation, self.io);
            self.c.common_rest(u, self.io);
            self.c.item_update(key, self.io);
            return Ok(());
        }
        let server_placeable = (o.kind == Kind::Placeable).then(|| self.io.peek.server_placeable(key)).flatten().map(|s| (s.f498, s.f49c));
        let mut block = o.block;
        let mut h = FadeHost::new(Ctx { now_ms: now, player, peek: self.io.peek }, 0, o, &mut self.c.tally, &mut self.c.area_objects);
        if u.mask & 1 != 0 {
            crate::client_doors::set_position(&mut block, &mut h, u.position.map(f32::from_bits), server_placeable);
        }
        if u.mask & 2 != 0 {
            crate::client_doors::set_orientation(&mut block, u.orientation.map(f32::from_bits));
        }
        o.block = block;
        if u.mask & 3 != 0
            && let Some(i) = o.instance
        {
            let (at, facing) = crate::client_doors::transform(&o.block);
            self.io.scene.set_transform(i, at, facing);
        }
        self.c.common_rest(u, self.io);
        Ok(())
    }

    fn creature_delete(&mut self, d: &Deletion) -> Applied {
        let cd = CreatureDelete::from(d);
        let key = cd.id & ID_MASK;
        let tag = self.c.tag_of(key, self.io.peek);
        let known = self.c.objects.get(&key).is_some_and(|o| o.kind == Kind::Creature);
        let mut h = LifeIo::new(self.c, self.io.peek, key);
        creature_apply::apply_creature_delete(&cd, &mut h);
        let corpse = h.corpse;
        drop(h);
        let what = if !known {
            "the client does not have it".to_string()
        } else if cd.dead != 0 {
            if corpse { "corpse: into the area's ring of four".to_string() } else { "corpse: its appearance's body bag has a corpse model (not in the ring)".to_string() }
        } else if cd.hidden != 0 {
            format!("hidden at once, removed after {} ms", if cd.instant != 0 { 0 } else { 45_000 })
        } else {
            format!("fade out, removed {} ms after it (delay {} ms)", if cd.instant != 0 { 0 } else { 45_000 }, cd.dword)
        };
        let locked = self.c.objects.get(&key).is_some_and(|o| o.block.fade_locked == 1);
        self.c.log.push(format!("ui: client: D creature {key:#x} \"{tag}\" ({what}{})", if locked { "fade locked" } else { "" }));
        Ok(())
    }

    fn object_delete(&mut self, kind: Kind, d: &Deletion) -> Applied {
        let key = d.id.raw() & ID_MASK;
        let tag = self.c.tag_of(key, self.io.peek);
        let known = self.c.objects.contains_key(&key);
        let (answer, destroyed) = {
            let mut h = ObjIo::new(self.c, self.io.peek, None, kind, key);
            let answer = match kind {
                Kind::Door => door_apply::apply_door_delete_record(&DoorDelete::from(d), &mut h),
                _ => placeable_apply::apply_placeable_delete_record(&PlaceableDelete::from(d), &mut h),
            };
            let destroyed = h.destroyed.take();
            h.finish();
            (answer, destroyed)
        };
        let what = match (kind, destroyed.is_some(), known) {
            (_, _, false) => "the client does not have it".to_string(),
            (_, true, _) => "removed at once (the object array's Delete and the destructor)".to_string(),
            (Kind::Placeable, _, _) => {
                let p = PlaceableDelete::from(d);
                let time = if p.instant != 0 { 0 } else { 45_000 };
                if p.hidden != 0 { format!("hidden at once, removed after {time} ms") } else { format!("fade out after {} ms, removed {time} ms after it", p.dword) }
            }
            _ => format!("handler answered {answer}"),
        };
        self.c.log.push(format!("ui: client: D {} {key:#x} \"{tag}\" ({what})", kind.name()));
        if let Some(o) = destroyed {
            self.c.objects.insert(o.id, o);
            let id = key;
            self.c.remove(id, "its 'D' destroyed it", self.io.scene);
        }
        Ok(())
    }
}

impl SessionApply for Apply<'_, '_, '_> {
    fn unload_module(&mut self) -> Applied {
        self.c.player_creature_raw = None;
        let ids: Vec<u32> = {
            let mut ids: Vec<u32> = self.c.objects.keys().copied().collect();
            ids.sort_unstable();
            ids
        };
        let held = ids.len();
        let hidden_before = self.c.tally.hidden;
        let mut log = std::mem::take(&mut self.c.log);
        for id in ids {
            self.c.remove(id, "3/8", self.io.scene);
        }
        // The per-object removal lines are this one's.
        self.c.log.clear();
        let hidden = self.c.tally.hidden - hidden_before;
        log.push(format!("ui: client: 3/8: {hidden} instances hidden, {held} objects deleted; the module {} unloaded (the next is the viewer's)", self.c.area.module));
        self.c.log = log;
        self.c.module = false;
        self.c.client_area = Default::default();
        self.c.area_objects.clear();
        self.c.ai_list.clear();
        self.c.last_trailer = None;
        // The object array renewed: the items too; the next module loads (GetAreaNotReadyToDisplay).
        self.c.looks.clear();
        self.c.items.clear();
        self.c.things.clear();
        self.c.pending_dress.clear();
        self.c.area_not_ready = true;
        Ok(())
    }
}

impl PlayerApply for Apply<'_, '_, '_> {
    /// 5/2: SetPlayerCreature, the camera's follow; the viewer's control entry is
    /// called once with what the handler did. Its 'p' 14/2 reply (`SendPartyMessage`) is not sent (wave 5): counted.
    fn object_control(&mut self, id: ClientId) -> Applied {
        let key = id.raw() & ID_MASK;
        let mut h = LifeIo::new(self.c, self.io.peek, key);
        let applied = creature_apply::apply_set_player_creature(id.raw(), &mut h);
        let camera = h.camera_follow;
        drop(h);
        let instance = if id.is_invalid() { None } else { self.c.instance_of(key) };
        let control = Control { id: if id.is_invalid() { INVALID } else { key }, instance, camera_follow: camera, applied };
        let tag = if id.is_invalid() { String::new() } else { self.c.tag_of(key, self.io.peek) };
        self.c.log.push(format!(
            "ui: client: 5/2 {:#x} \"{tag}\" -> control (instance {instance:?}, camera follows: {camera}, handler answered {})",
            control.id,
            u8::from(applied)
        ));
        (self.io.control)(&control);
        Ok(())
    }
}

impl ObjectApply for Apply<'_, '_, '_> {
    fn create_object(&mut self, id: ClientId, object_type: u8, body: &CreateBody) -> Applied {
        if !self.c.module {
            // A 3/8 deleted the client's module and nothing made the next one: until wave 4 brings it by 3/1 and 4/1 the
            // viewer must call `set_area` after every 3/8 (playsim.rs `client_frame` does). Every 'A' the handlers
            // refuse for it (their `module` answers None) says so, not only the first.
            self.c.tally.refused_no_module += 1;
            self.c.log.push(format!(
                "ui: client: A {:#x} of type {object_type} refused: the client has no module since the last 3/8 and set_area was not called (refused so: {})",
                id.raw() & ID_MASK,
                self.c.tally.refused_no_module
            ));
        }
        match object_type {
            5 => self.creature_add(id, body),
            10 => self.object_add(Kind::Door, id, body),
            9 => self.object_add(Kind::Placeable, id, body),
            6 => self.c.item_add(id, body, self.io),
            7 => self.c.trigger_add(id, body, self.io),
            _ => Err(crate::client_doors::aoe_decline()),
        }
    }

    fn delete_object(&mut self, d: &Deletion) -> Applied {
        match d.object_type {
            5 => self.creature_delete(d),
            10 => self.object_delete(Kind::Door, d),
            9 => self.object_delete(Kind::Placeable, d),
            6 => self.c.item_delete(d, self.io),
            7 => self.c.trigger_delete(d, self.io),
            _ => Err(crate::client_doors::aoe_decline()),
        }
    }

    /// The 'W' record: the load steps and the load screen are not the render client's (the viewer's
    /// load hold reads `last_trailer`); taken over, so the decoder goes on.
    fn end_of_update(&mut self, stage: u8, stages: u8) -> Applied {
        self.c.last_trailer = Some((stage, stages));
        Ok(())
    }

    fn appearance(&mut self, id: ClientId, a: &tsl_net::update::Appearance) -> Applied {
        self.c.appearance_record(id, a, self.io)
    }

    fn update_object(&mut self, u: &UpdateObject) -> Applied {
        if u.object_type == 5 {
            let applied = crate::client_update::apply(self.c, u, self.io);
            if applied.is_err() {
                *self.c.tally.declined_bits.entry((5, u.mask)).or_default() += 1;
            }
            return applied;
        }
        if !matches!(u.object_type, 6 | 7 | 9 | 10) {
            return Err(crate::client_doors::aoe_decline());
        }
        self.object_update(u)
    }
}

impl ItemApply for Apply<'_, '_, '_> {}
impl FeedbackApply for Apply<'_, '_, '_> {}
impl SoundApply for Apply<'_, '_, '_> {}
impl BnxApply for Apply<'_, '_, '_> {}

impl ClientWorld for Apply<'_, '_, '_> {
    fn reply(&mut self, _frame: Vec<u8>) {
        self.c.tally.count("a reply to the server (not sent: wave 4 and 5)");
    }
}

// --- the creature's life handlers' host ---------------------------------------------------------------------------

/// `LifeHost` over the client: the record's creature (`key`), a creature the 'A' handler makes (`pending` until
/// `AddExternalObject` puts it in the array), the module, the player creature, the area's corpse ring.
struct LifeIo<'a> {
    c: &'a mut RenderClient,
    peek: &'a dyn ServerPeek,
    key: u32,
    pending: Option<ClientObject>,
    made: bool,
    corpse: bool,
    camera_follow: bool,
}

impl<'a> LifeIo<'a> {
    fn new(c: &'a mut RenderClient, peek: &'a dyn ServerPeek, key: u32) -> LifeIo<'a> {
        LifeIo { c, peek, key, pending: None, made: false, corpse: false, camera_follow: false }
    }

    fn current(&mut self) -> Option<&mut ClientObject> {
        match self.pending.as_mut() {
            Some(p) => Some(p),
            None => self.c.objects.get_mut(&self.key),
        }
    }

    fn on_block(&mut self, f: impl FnOnce(&mut client_object::ClientObject, &mut FadeHost)) {
        let ctx = Ctx { now_ms: self.c.now_ms, player: self.c.player_creature(), peek: self.peek };
        let key = self.key;
        let c = &mut *self.c;
        if !on_block(&mut c.objects, self.pending.as_mut(), key, ctx, &mut c.tally, &mut c.area_objects, f) {
            c.tally.count("life: a fade step without the creature");
        }
    }
}

impl LifeHost for LifeIo<'_> {
    fn find_creature(&mut self, id: u32) -> bool {
        let key = id & ID_MASK;
        self.c.objects.get(&key).is_some_and(|o| o.kind == Kind::Creature) || self.pending.as_ref().is_some_and(|p| p.id == key)
    }

    fn player_creature(&mut self) -> Option<u32> {
        self.c.player_creature_raw
    }

    fn load(&mut self, field: LifeField) -> u32 {
        let key = self.key;
        let peek = self.peek;
        // The appearance block's row: the 'P' record's (client_appearance.rs), else the row of the
        // creature wave 1 dresses (no 'P' came).
        let row = self.c.appearance_row(key);
        let Some(o) = self.current() else { return 0 };
        match field {
            LifeField::E4 => o.block.fade_locked,
            LifeField::Area => o.block.area,
            LifeField::Id => o.block.id,
            LifeField::AppearanceRow => match (row, o.fields.get(&APPEARANCE_ROW)) {
                (Some(row), _) => u32::from(row),
                (None, Some(&row)) => row,
                (None, None) => peek.creature_to_dress(key).map_or(0, |c| u32::from(c.stats.appearance_type)),
            },
            f => o.fields.get(&f.at().0).copied().unwrap_or(0),
        }
    }

    fn step(&mut self, step: LifeStep) {
        match step {
            LifeStep::Set { field, value } => {
                let Some(o) = self.current() else { return };
                match field {
                    LifeField::E4 => o.block.fade_locked = value,
                    f => {
                        o.fields.insert(f.at().0, value);
                    }
                }
            }
            LifeStep::NewCreature => {
                self.pending = Some(ClientObject::new(self.key, Kind::Creature));
                self.made = true;
            }
            LifeStep::SetId(id) => {
                if let Some(o) = self.current() {
                    o.block.id = id;
                }
            }
            LifeStep::SetArea(area) => self.on_block(|b, h| b.set_area(h, area)),
            LifeStep::SetInParty(v) => {
                if let Some(o) = self.current() {
                    o.in_party = v;
                }
            }
            LifeStep::SetPosition(p) => {
                if let Some(o) = self.current() {
                    o.block.position = p.map(f32::from_bits);
                }
            }
            LifeStep::SetOrientation(v) => {
                if let Some(o) = self.current() {
                    crate::client_doors::set_orientation(&mut o.block, v.map(f32::from_bits));
                }
            }
            LifeStep::AddToAiMaster => {
                if !self.c.ai_list.contains(&self.key) {
                    self.c.ai_list.push(self.key);
                }
            }
            LifeStep::DesiredFade([a, b, c, d]) => self.on_block(|blk, h| blk.set_desired_fade_state(h, a as u8, b, c, d)),
            LifeStep::Fade(a) => self.on_block(|blk, h| blk.set_fade_state(h, a as u8)),
            LifeStep::BodyBag(id) => {
                self.corpse = true;
                let mut area = std::mem::take(&mut self.c.client_area);
                {
                    let mut h = RingHost { c: self.c, peek: self.peek };
                    area.record_corpse(&mut h, id);
                }
                self.c.client_area = area;
            }
            LifeStep::SetPlayerCreature(id) => {
                self.c.player_creature_raw = (id != INVALID).then_some(id);
            }
            LifeStep::CameraFollow(_) => self.camera_follow = true,
            LifeStep::PartyEffect(_) => self.c.tally.count("life: (the party's effect toggle)"),
            LifeStep::JoinArea(_) => self.c.tally.count("life: dispatch table (joins the area's scene)"),
            LifeStep::Vtable0xbc => self.c.tally.count("life: dispatch table"),
            LifeStep::SetCombatState(_) => self.c.tally.count("life: SetCombatState"),
            LifeStep::Call740fe0 => self.c.tally.count("life:"),
            LifeStep::PlayerObject(_) => self.c.tally.count("life: the old creature's player"),
            LifeStep::PlayerByIdDropped(_) => self.c.tally.count("life: GetPlayerByGameObjectID (dropped)"),
            LifeStep::MaxHitPoints => self.c.tally.count("life: GetMaxHitPoints (dropped)"),
            LifeStep::AttachToArea => self.c.tally.count("life: AttachPlayerGameObjectToArea"),
            LifeStep::AddEffect | LifeStep::RemoveEffect => self.c.tally.count("life: the 0x138b effect"),
            LifeStep::SendPartyMessage => self.c.tally.count("life: SendPartyMessage 14/2 (not sent: wave 5)"),
            LifeStep::Call7736d0 => self.c.tally.count("life:"),
        }
    }

    fn module(&mut self) -> Option<Module> {
        self.c.module.then_some(Module { m40: 1, area: AREA, area_188: AREA, area_flags: 0 })
    }

    fn add_external_object(&mut self, id: u32) -> u8 {
        let key = id & ID_MASK;
        if self.c.objects.contains_key(&key) {
            return 1;
        }
        match self.pending.take() {
            Some(p) => {
                self.c.objects.insert(key, p);
                0
            }
            None => 1,
        }
    }

    fn server_creature(&mut self) -> bool {
        self.peek.server_creature(self.key)
    }

    fn body_bag(&mut self, row: u16) -> Option<u32> {
        int_cell(self.c.tables.appearance.as_deref()?, u32::from(row), "Body_Bag").map(|v| v as u32)
    }

    fn corpse(&mut self, bag: u32) -> Option<u32> {
        int_cell(self.c.tables.bodybag.as_deref()?, bag, "Corpse").map(|v| v as u32)
    }

    fn is_player(&mut self, id: u32) -> bool {
        // GetPlayerByGameObjectID: in single player the one player's game object is the player creature.
        self.c.player_creature().is_some_and(|p| p == id & ID_MASK)
    }

    fn follow_global(&mut self) -> u32 {
        0
    }
}

/// The corpse ring's `AreaHost`: the creatures and placeables of the client's array, their
/// fades on their blocks. A creature's (its body bag's placeable) is not held by the client (counted: the
/// ring then finds no bag); the server placeable's store is a write to the server the viewer does not make
/// (counted). The area's other calls are not reached from the ring.
struct RingHost<'a> {
    c: &'a mut RenderClient,
    peek: &'a dyn ServerPeek,
}

impl RingHost<'_> {
    fn fade(&mut self, object: u32, f: impl FnOnce(&mut client_object::ClientObject, &mut FadeHost)) {
        let ctx = Ctx { now_ms: self.c.now_ms, player: self.c.player_creature(), peek: self.peek };
        let c = &mut *self.c;
        on_block(&mut c.objects, None, object & ID_MASK, ctx, &mut c.tally, &mut c.area_objects, f);
    }
}

impl AreaHost for RingHost<'_> {
    fn set_blend(&mut self, _v: f32) {}
    fn set_shadow_alpha(&mut self, _v: f32) {}
    fn lightning_shadow_alpha(&mut self) -> f32 {
        0.0
    }
    fn set_fog(&mut self, _near: f32, _far: f32, _colour: [f32; 3]) {}
    fn set_sun_diffuse(&mut self, _on: i32, _colour: [f32; 3]) {}
    fn set_sun_ambient(&mut self, _on: i32, _colour: [f32; 3]) {}
    fn player_creature(&mut self) -> u32 {
        self.c.player_creature().unwrap_or(0)
    }
    fn creature_light(&mut self, _creature: u32, _which: i32) {}
    fn rand(&mut self) -> i32 {
        0
    }
    fn object_flag(&mut self, _object: u32, _value: u32) {}
    fn fog_object_range(&mut self, _object: u32, _near: f32, _far: f32) {}
    fn fog_object_colour(&mut self, _object: u32, _colour: [f32; 3]) {}
    fn set_clear_colour(&mut self, _text: &str) {}
    fn control_part(&mut self, _text: &str) {}
    fn sound_object(&mut self, _id: u32) -> u32 {
        0
    }
    fn sound_object_update_time_of_day(&mut self, _sound: u32) {}
    /// GetCreatureByGameObjectID: the creature's handle is its id (server form), 0 for none.
    fn creature(&mut self, id: u32) -> u32 {
        let key = id & ID_MASK;
        if self.c.objects.get(&key).is_some_and(|o| o.kind == Kind::Creature) { key } else { 0 }
    }
    fn creature_body_id(&mut self, _creature: u32) -> u32 {
        self.c.tally.count("ring: a creature's (its body bag; not held)");
        INVALID
    }
    fn placeable(&mut self, id: u32) -> u32 {
        let key = id & ID_MASK;
        if id != INVALID && self.c.objects.get(&key).is_some_and(|o| o.kind == Kind::Placeable) { key } else { 0 }
    }
    fn server_placeable(&mut self, placeable: u32) -> u32 {
        if self.peek.server_placeable(placeable).is_some() { placeable } else { 0 }
    }
    fn set_server_placeable_flag(&mut self, _server: u32, _value: u32) {
        self.c.tally.count("ring: the server placeable's = 1 (a write to the server, not made)");
    }
    fn set_desired_fade_state(&mut self, object: u32, a: i32, b: i32, c: i32, d: i32) {
        self.fade(object, |blk, h| blk.set_desired_fade_state(h, a as u8, b as u32, c as u32, d as u32));
    }
    fn set_fade_state(&mut self, object: u32, state: i32) {
        self.fade(object, |blk, h| blk.set_fade_state(h, state as u8));
    }
    fn set_creature_flag(&mut self, creature: u32, value: u32) {
        if let Some(o) = self.c.objects.get_mut(&(creature & ID_MASK)) {
            o.block.fade_locked = value;
        }
    }
    fn module_ramp_times(&mut self) -> Option<[f32; 2]> {
        None
    }
    fn refresh_ambience(&mut self, _object: u32) {}
    fn delete_light(&mut self, _light: u32) {}
}

// --- the door's and placeable's handlers' host --------------------------------------------------------------------

/// net's `ObjectHost` over the client, for the door's, placeable's and trigger's 'A', 'U' and 'D': the record's object
/// (`key`), the one the 'A' makes (`pending` until `AddExternalObject`), the object a 'D' took out of the array
/// (`deleted`, then `destroyed` once its destructor is called), the 2DAs, the talk table (`res`), the server's direct
/// reads.
pub(crate) struct ObjIo<'a> {
    c: &'a mut RenderClient,
    peek: &'a dyn ServerPeek,
    res: Option<&'a Resources>,
    kind: Kind,
    key: u32,
    pending: Option<ClientObject>,
    deleted: Option<ClientObject>,
    pub(crate) destroyed: Option<ClientObject>,
    pub(crate) made: bool,
}

impl<'a> ObjIo<'a> {
    pub(crate) fn new(c: &'a mut RenderClient, peek: &'a dyn ServerPeek, res: Option<&'a Resources>, kind: Kind, key: u32) -> ObjIo<'a> {
        ObjIo { c, peek, res, kind, key, pending: None, deleted: None, destroyed: None, made: false }
    }

    fn current(&mut self) -> Option<&mut ClientObject> {
        match self.pending.as_mut() {
            Some(p) => Some(p),
            None => self.c.objects.get_mut(&self.key),
        }
    }

    fn on_block(&mut self, f: impl FnOnce(&mut client_object::ClientObject, &mut FadeHost)) {
        let ctx = Ctx { now_ms: self.c.now_ms, player: self.c.player_creature(), peek: self.peek };
        let key = self.key;
        let c = &mut *self.c;
        if !on_block(&mut c.objects, self.pending.as_mut(), key, ctx, &mut c.tally, &mut c.area_objects, f) {
            c.tally.count("object: a fade step without the object");
        }
    }

    /// The handler is done: an object it took out of the array and did not destroy goes back (the game's would leak
    /// nothing reaches here in the handlers standalone).
    pub(crate) fn finish(&mut self) {
        if let Some(o) = self.deleted.take() {
            self.c.tally.count("object: deleted from the array, not destroyed");
            self.c.objects.insert(o.id, o);
        }
        if self.pending.take().is_some() {
            self.c.tally.count("object: made and never added to the array");
        }
    }
}

impl LocText for ObjIo<'_> {
    /// `ReadCExoLocStringClient`: the string, or the talk table's entry.
    fn loc_text(&mut self, loc: &LocWire) -> Vec<u8> {
        match loc {
            LocWire::Text(t) => t.clone(),
            LocWire::StrRef { strref, .. } => match self.res {
                Some(res) if *strref != u32::MAX => res.talk_text(*strref).into_bytes(),
                _ => Vec::new(),
            },
        }
    }
}

impl NetObjectHost for ObjIo<'_> {
    fn module(&mut self) -> Option<ModuleArea> {
        self.c.module.then_some(ModuleArea { area: AREA, area_188: AREA })
    }
    fn string_entry(&mut self, table: u32, row: u32, column: &'static str) -> Option<Vec<u8>> {
        self.c.tables.by_offset(table)?.get(row as usize, column).map(|s| s.as_bytes().to_vec())
    }
    fn int_entry(&mut self, table: u32, row: u32, column: &'static str) -> Option<i32> {
        int_cell(self.c.tables.by_offset(table)?, row, column)
    }
    fn find_door(&mut self, id: u32) -> bool {
        self.c.objects.get(&(id & ID_MASK)).is_some_and(|o| o.kind == Kind::Door)
    }
    fn find_placeable(&mut self, id: u32) -> bool {
        self.c.objects.get(&(id & ID_MASK)).is_some_and(|o| o.kind == Kind::Placeable)
    }
    fn find_object(&mut self, id: u32) -> bool {
        self.c.objects.contains_key(&(id & ID_MASK))
    }
    fn add_external_object(&mut self, id: u32) -> u8 {
        let key = id & ID_MASK;
        if self.c.objects.contains_key(&key) {
            return 1;
        }
        match self.pending.take() {
            Some(p) => {
                self.c.objects.insert(key, p);
                0
            }
            None => 1,
        }
    }
    fn delete_object(&mut self, id: u32) -> (u8, bool) {
        match self.c.objects.remove(&(id & ID_MASK)) {
            Some(o) => {
                self.deleted = Some(o);
                (0, true)
            }
            None => (0, false),
        }
    }
    fn deleted_cast(&mut self) -> bool {
        self.deleted.is_some()
    }
    fn as_placeable(&mut self) -> bool {
        self.c.objects.get(&self.key).is_some_and(|o| o.kind == Kind::Placeable)
    }
    fn low_gore(&mut self) -> bool {
        // The client options' : the viewer has no low-gore option (off).
        false
    }
    fn server_app(&mut self) -> bool {
        true
    }
    fn client_to_server(&mut self, id: u32) -> u32 {
        if id == INVALID { INVALID } else { id & ID_MASK }
    }
    fn server_placeable(&mut self, id: u32) -> Option<ServerPlaceable> {
        let s = self.peek.server_placeable(id);
        if s.is_some() {
            self.c.tally.count("peek: the server placeable's");
        }
        s
    }
    fn server_to_client(&mut self, id: u32) -> u32 {
        if id == INVALID { INVALID } else { id | 0x8000_0000 }
    }
    fn find_creature(&mut self, id: u32) -> bool {
        id != 0 && self.c.objects.get(&(id & ID_MASK)).is_some_and(|o| o.kind == Kind::Creature)
    }
    fn creature_model(&mut self) -> bool {
        false
    }
    fn creature_looping_animation(&mut self) -> u16 {
        0
    }
    fn creature_id(&mut self) -> u32 {
        INVALID
    }
    fn area_has(&mut self, id: u32) -> bool {
        let area = std::mem::take(&mut self.c.client_area);
        let has = {
            let mut h = RingHost { c: self.c, peek: self.peek };
            area.is_corpse_body(&mut h, id as i32)
        };
        self.c.client_area = area;
        has
    }
    fn server_tint(&mut self) -> Option<(u8, u32)> {
        match self.kind {
            Kind::Door => self.peek.door_tint(self.key),
            _ => self.peek.placeable_tint(self.key),
        }
    }
    fn gob(&mut self) -> bool {
        self.current().is_some_and(|o| !o.model.is_empty())
    }
    /// The placeable's dispatch table.
    fn model_text(&mut self) -> Vec<u8> {
        self.current().and_then(|o| o.texts.get(&0xfc).cloned()).unwrap_or_default()
    }
    fn aoe_load(&mut self, _kind: u32) -> bool {
        false
    }
    fn object_type(&mut self, id: u32) -> Option<u8> {
        self.c.objects.get(&(id & ID_MASK)).map(|o| o.kind.type_byte())
    }
    fn area_108(&mut self) -> u32 {
        0
    }
    fn debug_info(&mut self, _object_type: u8, _id: u32) -> u32 {
        0
    }
    fn in_game_gui(&mut self) -> bool {
        false
    }
    fn find_trigger(&mut self, id: u32) -> bool {
        self.c.objects.get(&(id & ID_MASK)).is_some_and(|o| o.kind == Kind::Trigger)
    }
    fn deleted_trigger(&mut self) -> bool {
        self.deleted.as_ref().is_some_and(|o| o.kind == Kind::Trigger)
    }
    fn special_display(&mut self) -> u32 {
        0
    }
    fn load(&mut self, at: u32) -> u32 {
        let Some(o) = self.current() else { return 0 };
        match at {
            0x4 => o.block.id,
            0xe4 => o.block.fade_locked,
            at => o.fields.get(&at).copied().unwrap_or(0),
        }
    }
    fn step(&mut self, step: ObjStep) {
        match step {
            ObjStep::Set { at, value } => {
                let Some(o) = self.current() else { return };
                if at == 0xe4 {
                    o.block.fade_locked = value;
                } else {
                    o.fields.insert(at, value);
                }
            }
            ObjStep::SetByte { at, value } => {
                if let Some(o) = self.current() {
                    o.fields.insert(at, u32::from(value));
                }
            }
            ObjStep::Uninitialized { .. } => {}
            ObjStep::Text { at, text } => {
                if let Some(o) = self.current() {
                    o.texts.insert(at, text);
                }
            }
            ObjStep::New(object_host::Kind::Door) => {
                self.pending = Some(ClientObject::new(self.key, Kind::Door));
                self.made = true;
            }
            ObjStep::New(object_host::Kind::Placeable) => {
                self.pending = Some(ClientObject::new(self.key, Kind::Placeable));
                self.made = true;
            }
            ObjStep::New(object_host::Kind::Trigger) => {
                self.pending = Some(ClientObject::new(self.key, Kind::Trigger));
                self.made = true;
            }
            ObjStep::New(_) => self.c.tally.count("object: a new map pin or area of effect"),
            ObjStep::LoadModel { resref, .. } => {
                let model = String::from_utf8_lossy(resref.split(|&b| b == 0).next().unwrap_or(&[])).into_owned();
                if let Some(o) = self.current() {
                    o.model = model;
                }
            }
            ObjStep::SetId(id) => {
                if let Some(o) = self.current() {
                    o.block.id = id;
                }
            }
            ObjStep::SetArea(area) => self.on_block(|b, h| b.set_area(h, area)),
            ObjStep::VisibilityOnSetArea(_) => self.on_block(|b, h| b.set_object_visibility_on_set_area(h)),
            ObjStep::AddToAiMaster => {
                if !self.c.ai_list.contains(&self.key) {
                    self.c.ai_list.push(self.key);
                }
            }
            ObjStep::DoorOpenState(s) => {
                if let Some(o) = self.current() {
                    o.open_state = Some(s);
                }
            }
            ObjStep::Tint(bits) => {
                let made = self.made;
                if let Some(o) = self.current() {
                    o.tint = Some(bits);
                }
                if !made {
                    self.c.tally.count("object: a tint on a known object (the instance keeps its draw items' tint)");
                }
            }
            ObjStep::DesiredFade([a, b, c, d]) => self.on_block(|blk, h| blk.set_desired_fade_state(h, a as u8, b, c, d)),
            ObjStep::Fade(a) => self.on_block(|blk, h| blk.set_fade_state(h, a as u8)),
            ObjStep::Destroy => {
                if let Some(o) = self.deleted.take() {
                    self.destroyed = Some(o);
                }
            }
            ObjStep::JoinArea(_) => self.c.tally.count("object: dispatch table (joins the area's scene)"),
            ObjStep::DoorAnimation(a) | ObjStep::Animate(a) => {
                // and dispatch table : set on the object's state once the 'A' has made its instance.
                if let Some(o) = self.current() {
                    o.animated = Some(a);
                }
            }
            ObjStep::AreaTransition(_) => self.c.tally.count("object: SetIsAreaTransition"),
            ObjStep::HitcheckIgnore(_) | ObjStep::HitcheckRemove(_) => self.c.tally.count("object: the hit-check ignore list"),
            ObjStep::VoidReturn(_) => {}
            ObjStep::PlaceableAppearance(row) => {
                if let Some(o) = self.current() {
                    o.fields.insert(crate::client_doors::APPEARANCE, row);
                }
            }
            ObjStep::LoadLight => self.c.tally.count("object: CSWCPlaceable::LoadLight (the model's own lights draw)"),
            ObjStep::Vertices { count } => {
                if let Some(o) = self.current() {
                    o.fields.insert(0x130, count);
                    o.vertices = vec![[0; 3]; count as usize];
                }
            }
            ObjStep::Vertex { index, xyz } => {
                if let Some(v) = self.current().and_then(|o| o.vertices.get_mut(index as usize)) {
                    *v = xyz;
                }
            }
            ObjStep::TriggerCursor(c) => {
                if let Some(o) = self.current() {
                    o.fields.insert(crate::client_doors::CURSOR, c);
                }
            }
            ObjStep::AddToRenderList(_) | ObjStep::DisplayTrigger(_) | ObjStep::SpecialDisplay(_) | ObjStep::RemoveFromRenderList => {
                self.c.tally.count("trigger: the render list (sa-mines-traps-scene draws it)")
            }
            ObjStep::TriggerHilite(_) => self.c.tally.count("trigger: the hilite (sa-mines-traps-scene)"),
            ObjStep::FireAndForget(_) | ObjStep::OneShotSound { .. } => self.c.tally.count("trigger: a trap's explosion or disarm (animation and sound: sa-mines-traps-scene)"),
            ObjStep::DefaultTexture => self.c.tally.count("object: dispatch table DEFAULT texture"),
            ObjStep::TakeModel | ObjStep::LoopingAnimation(_) | ObjStep::RemoveCreatureFromAi => self.c.tally.count("object: the placeable takes a creature's model"),
            _ => self.c.tally.count("object: a step of another object type's handler"),
        }
    }
}
