//! tsl-session/src/coop.rs
//!
//! Project Redemption's standalone co-op protocol: the frames a host's engine and a guest's engine
//! exchange over [`crate::tcp::TcpTransport`] (a u32 little-endian length, then the frame).
//!
//! The model is the one the old DLL proved ("replica co-op"): the host's simulation is the
//! authority; the guest loads the host's save (streamed with the BNXF / BNXD codecs of
//! [`crate::bnx::small`], which the transport already treats as bulk), runs it without its own AI,
//! scripts or combat, and takes the host's creatures, doors and fights as the host sends them.
//! The guest drives one party member: its moves and its client messages go to the host, which
//! applies them to that creature.
//!
//! Every frame is `PRC`, a kind letter and the body. Integers are little-endian, strings a u16
//! length and UTF-8 bytes. Decoding is total: any byte string gives a frame or an error, never a
//! panic.
//!
//! **Ids** are the host's server object ids throughout. A guest that loaded the host's save has
//! the same ids for everything the save held (the save keeps each object's ObjectId); a creature
//! the host made after the save is announced by [`Frame::Spawn`] and the guest maps its own id to
//! the host's.

use tsl_net::ids::ClientId;
use tsl_net::update::Attack;

/// The three bytes every co-op frame starts with.
pub const PREFIX: &[u8; 3] = b"PRC";
/// Bumped whenever a frame's layout changes; a hello with another number is refused by name.
pub const PROTOCOL: u16 = 3;
/// The port a host listens on unless told otherwise (kept for firewall rules).
pub const DEFAULT_PORT: u16 = 5121;
/// The UDP port used for LAN/VPN server browser discovery beacons and queries.
pub const DEFAULT_DISCOVERY_PORT: u16 = 5122;
/// Magic prefix for LAN discovery beacon packets (`PRCB`) and query packets (`PRCQ`).
pub const BEACON_PREFIX: &[u8; 4] = b"PRCB";
pub const QUERY_PREFIX: &[u8; 4] = b"PRCQ";
/// The longest string a frame carries.
pub const MAX_TEXT: usize = 4096;
/// The most entries of one list in one frame.
pub const MAX_ENTRIES: usize = 4096;
/// The largest character file (.bic) carried in a Hello or SpawnInfo frame.
pub const MAX_BIC: usize = 256 * 1024;

/// The kind letters.
pub mod kind {
    pub const HELLO: u8 = b'H';
    pub const VERDICT: u8 = b'V';
    pub const ASSIGN: u8 = b'A';
    pub const MOVE: u8 = b'M';
    pub const INPUT: u8 = b'I';
    pub const REPLICA: u8 = b'R';
    pub const SPAWN: u8 = b'S';
    pub const GONE: u8 = b'X';
    pub const COMBAT: u8 = b'C';
    pub const PAUSE: u8 = b'Z';
    pub const NOTICE: u8 = b'N';
    pub const TRAVEL: u8 = b'T';
    pub const PING: u8 = b'L';
    pub const BYE: u8 = b'Q';
}

/// Replica entry flags.
pub mod flag {
    /// The creature is dead.
    pub const DEAD: u8 = 1;
    /// The host is moving or acting for it (its action queue holds something other than following).
    pub const BUSY: u8 = 2;
    /// Running rather than walking.
    pub const RUNNING: u8 = 4;
    /// In combat.
    pub const COMBAT: u8 = 8;
    /// A member of the host's party.
    pub const PARTY: u8 = 16;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The frame ended inside a field.
    Short,
    /// Not a co-op frame (no `PRC`).
    Prefix,
    /// A kind letter this build does not know.
    Kind(u8),
    /// A field out of its range.
    Invalid(&'static str),
    /// Bytes after the body.
    Trailing,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::Short => write!(f, "the frame ended early"),
            DecodeError::Prefix => write!(f, "not a co-op frame"),
            DecodeError::Kind(k) => write!(f, "unknown co-op frame kind {k:#04x}"),
            DecodeError::Invalid(why) => write!(f, "invalid co-op frame: {why}"),
            DecodeError::Trailing => write!(f, "bytes after the co-op frame's body"),
        }
    }
}

/// What a guest's connection is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinKind {
    /// Fetch the host's game as a save (the menu's Join, before the game window opens).
    Download = 1,
    /// Play: the guest has the host's save loaded and takes a party member.
    Play = 2,
}

/// The guest's first frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    pub protocol: u16,
    pub join: JoinKind,
    /// The player's name, for the host's log and notices.
    pub name: String,
    /// The engine build (the crate version and the git describe when known).
    pub build: String,
    /// A digest of the game files both sides must share (see `fingerprint` in the engine); 0 for
    /// none.
    pub fingerprint: u64,
    /// Salted SHA-256 hash of the lobby password (`[0; 32]` when no password was entered).
    pub password_hash: [u8; 32],
    /// Optional CharGen `.bic` character file for the guest, used on `JoinKind::Play` when the
    /// host's party has no free companion yet.
    pub bic: Vec<u8>,
}

/// Pure-Rust FIPS 180-4 SHA-256 digest (used for lobby password hashing without extra crate deps).
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut buf = Vec::with_capacity((data.len() + 9 + 63) & !63);
    buf.extend_from_slice(data);
    buf.push(0x80);
    while (buf.len() % 64) != 56 {
        buf.push(0);
    }
    buf.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in buf.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Domain-separated SHA-256 hash of a lobby password (`[0; 32]` for an open/empty password).
pub fn password_hash(password: &str) -> [u8; 32] {
    if password.is_empty() {
        return [0u8; 32];
    }
    let mut input = Vec::with_capacity(14 + password.len());
    input.extend_from_slice(b"pr-coop-v3-pw:");
    input.extend_from_slice(password.as_bytes());
    sha256(&input)
}

/// Per-connection challenge-response digest binding a 32-byte server nonce to `password_hash`,
/// preventing passive pass-the-hash replay when hosts upgrade handshakes.
pub fn challenge_response(nonce: &[u8; 32], password: &str) -> [u8; 32] {
    let pw = password_hash(password);
    let mut input = Vec::with_capacity(16 + 32 + 32);
    input.extend_from_slice(b"pr-coop-v4-auth:");
    input.extend_from_slice(nonce);
    input.extend_from_slice(&pw);
    sha256(&input)
}

/// Constant-time comparison of two 32-byte digests.
pub fn constant_time_eq(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= std::hint::black_box(a[i] ^ b[i]);
    }
    std::hint::black_box(diff) == 0
}

/// LAN/VPN UDP discovery beacon announced by a live co-op host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LobbyBeacon {
    pub protocol: u16,
    pub lobby_id: u64,
    pub tcp_port: u16,
    pub players: u8,
    pub max_players: u8,
    pub has_password: bool,
    pub hotjoin: bool,
    pub fingerprint: u64,
    pub lobby_name: String,
    pub host_name: String,
    pub module: String,
    pub build: String,
}

/// Encodes a LAN discovery query (`PRCQ` + protocol u16).
pub fn encode_query() -> [u8; 6] {
    let p = PROTOCOL.to_le_bytes();
    [QUERY_PREFIX[0], QUERY_PREFIX[1], QUERY_PREFIX[2], QUERY_PREFIX[3], p[0], p[1]]
}

/// Returns `true` when `packet` is a valid LAN discovery query packet.
pub fn is_query(packet: &[u8]) -> bool {
    packet.len() >= 4 && &packet[..4] == QUERY_PREFIX
}

/// Encodes a [`LobbyBeacon`] into a compact UDP datagram (`PRCB` + fields).
pub fn encode_beacon(b: &LobbyBeacon) -> Vec<u8> {
    let mut w = W(BEACON_PREFIX.to_vec());
    let flags = (u8::from(b.has_password)) | (u8::from(b.hotjoin) << 1);
    w.u16(b.protocol)
        .u64(b.lobby_id)
        .u16(b.tcp_port)
        .u8(b.players)
        .u8(b.max_players)
        .u8(flags)
        .u64(b.fingerprint)
        .str(&b.lobby_name)
        .str(&b.host_name)
        .str(&b.module)
        .str(&b.build);
    w.0
}

/// Decodes a [`LobbyBeacon`] UDP datagram; refuses malformed or trailing bytes without panicking.
pub fn decode_beacon(packet: &[u8]) -> Result<LobbyBeacon, DecodeError> {
    if packet.len() < 4 || &packet[..4] != BEACON_PREFIX {
        return Err(DecodeError::Prefix);
    }
    let mut r = R(&packet[4..]);
    let protocol = r.u16()?;
    let lobby_id = r.u64()?;
    let tcp_port = r.u16()?;
    let players = r.u8()?;
    let max_players = r.u8()?;
    let flags = r.u8()?;
    let fingerprint = r.u64()?;
    let lobby_name = r.str()?;
    let host_name = r.str()?;
    let module = r.str()?;
    let build = r.str()?;
    r.finish()?;
    Ok(LobbyBeacon {
        protocol,
        lobby_id,
        tcp_port,
        players,
        max_players,
        has_password: (flags & 1) != 0,
        hotjoin: (flags & 2) != 0,
        fingerprint,
        lobby_name,
        host_name,
        module,
        build,
    })
}

/// The host's answer to a hello.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub ok: bool,
    /// Why not (or a welcome line).
    pub text: String,
    pub host_name: String,
    /// The module the host's game is in.
    pub module: String,
    /// Number of free companions currently available in the host's party in this area.
    pub free_companions: u8,
}

/// The creature the guest plays (a host id) and the host's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assign {
    pub creature: u32,
    pub host_creature: u32,
    pub module: String,
}

/// Where the guest's creature is, as the guest drives it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuestMove {
    pub seq: u32,
    pub position: [f32; 3],
    /// Radians about +z (atan2 of the orientation's y and x).
    pub facing: f32,
    pub running: bool,
    /// The guest is steering it this frame (keys, a click-to-move route): the host stops what it
    /// was doing with it.
    pub moving: bool,
}

/// One creature as the host has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReplicaEntry {
    pub id: u32,
    pub flags: u8,
    pub position: [f32; 3],
    pub facing: f32,
    /// The server's walk or PlayAnimation animation (`motion.animation`).
    pub motion_animation: u32,
    /// The object's animation (the combat round's, a death's).
    pub object_animation: u32,
    pub anim_serial: u32,
    pub movement_state: i32,
    pub current_hp: u32,
    pub max_hp: u32,
    pub bonus_hp: u32,
}

/// A door's open state as the host has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DoorState {
    pub id: u32,
    pub state: u8,
}

/// The host's creatures and doors around the guest, sent several times a second.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Replica {
    pub tick: u32,
    pub creatures: Vec<ReplicaEntry>,
    pub doors: Vec<DoorState>,
}

/// A creature the host made after the guest's save: what the guest needs to make it too.
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnInfo {
    pub id: u32,
    /// The UTC it was made from (empty when the host does not know it).
    pub template: String,
    pub tag: String,
    pub position: [f32; 3],
    pub facing: f32,
    pub faction: u32,
    /// Optional raw `.bic` bytes when this creature is a custom co-op guest character.
    pub bic: Vec<u8>,
}

/// An attack round the host resolved (tsl-sim's `ClientRound`).
#[derive(Clone, Debug, PartialEq)]
pub struct Round {
    pub attacker: u32,
    pub animation: u16,
    pub attacks: Vec<Attack>,
}

/// A bolt the host fired (tsl-sim's `ClientShot`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub attacker: u32,
    pub target: u32,
    pub origin: [f32; 3],
    pub point: [f32; 3],
    pub travel: u32,
    pub result: u8,
    pub hand: u32,
    pub ammunition: u8,
    pub sniper: bool,
    pub onward: u32,
}

/// What a frame of the host's fight showed (tsl-sim's `client_attacks` and `client_combat`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Combat {
    /// (attacker, the animations.2da row its client picked, the swing's ms).
    pub picks: Vec<(u32, i32, u32)>,
    pub rounds: Vec<Round>,
    pub shots: Vec<Shot>,
    /// The floating notes (the client id the number floats over, the kind, the amount).
    pub notes: Vec<(u32, u8, i32)>,
}

impl Combat {
    pub fn is_empty(&self) -> bool {
        self.picks.is_empty() && self.rounds.is_empty() && self.shots.is_empty() && self.notes.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Frame {
    Hello(Hello),
    Verdict(Verdict),
    Assign(Assign),
    Move(GuestMove),
    /// A client-to-server message ('p', major, minor, ...) for the guest's creature.
    Input(Vec<u8>),
    Replica(Replica),
    Spawn(Vec<SpawnInfo>),
    /// Creatures the host's area no longer has.
    Gone(Vec<u32>),
    Combat(Combat),
    /// A player paused (true) or unpaused the game; everyone follows.
    Pause(bool),
    /// A line for the other player's screen.
    Notice(String),
    /// The host is leaving for another module: the guest rejoins once it has arrived.
    Travel(String),
    Ping { seq: u32, echo: bool, ms: u32 },
    /// The connection is ending on purpose.
    Bye(String),
}

/// True for a frame that starts with [`PREFIX`].
pub fn is_coop(frame: &[u8]) -> bool {
    frame.len() >= 4 && &frame[..3] == PREFIX
}

// --- writing ---------------------------------------------------------------------------------------

struct W(Vec<u8>);

impl W {
    fn new(k: u8) -> W {
        let mut v = Vec::with_capacity(64);
        v.extend_from_slice(PREFIX);
        v.push(k);
        W(v)
    }
    fn u8(&mut self, v: u8) -> &mut W {
        self.0.push(v);
        self
    }
    fn u16(&mut self, v: u16) -> &mut W {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn u32(&mut self, v: u32) -> &mut W {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn i32(&mut self, v: i32) -> &mut W {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn u64(&mut self, v: u64) -> &mut W {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn f32(&mut self, v: f32) -> &mut W {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn vec3(&mut self, v: [f32; 3]) -> &mut W {
        v.iter().for_each(|&x| {
            self.f32(x);
        });
        self
    }
    fn bool(&mut self, v: bool) -> &mut W {
        self.u8(u8::from(v))
    }
    fn str(&mut self, s: &str) -> &mut W {
        let mut end = s.len().min(MAX_TEXT);
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        self.u16(end as u16);
        self.0.extend_from_slice(&s.as_bytes()[..end]);
        self
    }
    fn bytes(&mut self, b: &[u8]) -> &mut W {
        self.0.extend_from_slice(b);
        self
    }
    fn blob(&mut self, b: &[u8], cap: usize) -> &mut W {
        let len = b.len().min(cap);
        self.u32(len as u32);
        self.0.extend_from_slice(&b[..len]);
        self
    }
    fn count(&mut self, n: usize) -> &mut W {
        self.u16(n.min(MAX_ENTRIES) as u16)
    }
}

fn write_attack(w: &mut W, a: &Attack) {
    w.u32(a.target.0).u16(a.w12).u16(a.w14).u16(a.w08).u8(a.b5c).u16(a.w64).u16(a.damage).u32(a.b40).u32(a.b48).u8(a.b3a);
}

/// The frame's bytes. Lists longer than [`MAX_ENTRIES`] and strings longer than [`MAX_TEXT`] are cut.
pub fn encode(frame: &Frame) -> Vec<u8> {
    let mut w;
    match frame {
        Frame::Hello(h) => {
            w = W::new(kind::HELLO);
            w.u16(h.protocol).u8(h.join as u8).str(&h.name).str(&h.build).u64(h.fingerprint).bytes(&h.password_hash).blob(&h.bic, MAX_BIC);
        }
        Frame::Verdict(v) => {
            w = W::new(kind::VERDICT);
            w.bool(v.ok).str(&v.text).str(&v.host_name).str(&v.module).u8(v.free_companions);
        }
        Frame::Assign(a) => {
            w = W::new(kind::ASSIGN);
            w.u32(a.creature).u32(a.host_creature).str(&a.module);
        }
        Frame::Move(m) => {
            w = W::new(kind::MOVE);
            w.u32(m.seq).vec3(m.position).f32(m.facing).bool(m.running).bool(m.moving);
        }
        Frame::Input(f) => {
            w = W::new(kind::INPUT);
            w.bytes(f);
        }
        Frame::Replica(r) => {
            w = W::new(kind::REPLICA);
            w.u32(r.tick).count(r.creatures.len());
            for e in r.creatures.iter().take(MAX_ENTRIES) {
                w.u32(e.id).u8(e.flags).vec3(e.position).f32(e.facing).u32(e.motion_animation).u32(e.object_animation).u32(e.anim_serial).i32(e.movement_state).u32(e.current_hp).u32(e.max_hp).u32(e.bonus_hp);
            }
            w.count(r.doors.len());
            for d in r.doors.iter().take(MAX_ENTRIES) {
                w.u32(d.id).u8(d.state);
            }
        }
        Frame::Spawn(list) => {
            w = W::new(kind::SPAWN);
            w.count(list.len());
            for s in list.iter().take(MAX_ENTRIES) {
                w.u32(s.id).str(&s.template).str(&s.tag).vec3(s.position).f32(s.facing).u32(s.faction).blob(&s.bic, MAX_BIC);
            }
        }
        Frame::Gone(ids) => {
            w = W::new(kind::GONE);
            w.count(ids.len());
            for &id in ids.iter().take(MAX_ENTRIES) {
                w.u32(id);
            }
        }
        Frame::Combat(c) => {
            w = W::new(kind::COMBAT);
            w.count(c.picks.len());
            for &(a, row, ms) in c.picks.iter().take(MAX_ENTRIES) {
                w.u32(a).i32(row).u32(ms);
            }
            w.count(c.rounds.len());
            for r in c.rounds.iter().take(MAX_ENTRIES) {
                w.u32(r.attacker).u16(r.animation).count(r.attacks.len());
                for a in r.attacks.iter().take(MAX_ENTRIES) {
                    write_attack(&mut w, a);
                }
            }
            w.count(c.shots.len());
            for s in c.shots.iter().take(MAX_ENTRIES) {
                w.u32(s.attacker).u32(s.target).vec3(s.origin).vec3(s.point).u32(s.travel).u8(s.result).u32(s.hand).u8(s.ammunition).bool(s.sniper).u32(s.onward);
            }
            w.count(c.notes.len());
            for &(o, k, v) in c.notes.iter().take(MAX_ENTRIES) {
                w.u32(o).u8(k).i32(v);
            }
        }
        Frame::Pause(on) => {
            w = W::new(kind::PAUSE);
            w.bool(*on);
        }
        Frame::Notice(t) => {
            w = W::new(kind::NOTICE);
            w.str(t);
        }
        Frame::Travel(m) => {
            w = W::new(kind::TRAVEL);
            w.str(m);
        }
        Frame::Ping { seq, echo, ms } => {
            w = W::new(kind::PING);
            w.u32(*seq).bool(*echo).u32(*ms);
        }
        Frame::Bye(t) => {
            w = W::new(kind::BYE);
            w.str(t);
        }
    }
    w.0
}

// --- reading ---------------------------------------------------------------------------------------

struct R<'a>(&'a [u8]);

impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        if self.0.len() < n {
            return Err(DecodeError::Short);
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, DecodeError> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().map_err(|_| DecodeError::Short)?))
    }
    fn u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| DecodeError::Short)?))
    }
    fn i32(&mut self) -> Result<i32, DecodeError> {
        Ok(self.u32()? as i32)
    }
    fn u64(&mut self) -> Result<u64, DecodeError> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().map_err(|_| DecodeError::Short)?))
    }
    fn f32(&mut self) -> Result<f32, DecodeError> {
        let v = f32::from_bits(self.u32()?);
        if !v.is_finite() {
            return Err(DecodeError::Invalid("a non-finite float"));
        }
        Ok(v)
    }
    fn vec3(&mut self) -> Result<[f32; 3], DecodeError> {
        Ok([self.f32()?, self.f32()?, self.f32()?])
    }
    fn bool(&mut self) -> Result<bool, DecodeError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(DecodeError::Invalid("a flag other than 0 or 1")),
        }
    }
    fn str(&mut self) -> Result<String, DecodeError> {
        let n = self.u16()? as usize;
        if n > MAX_TEXT {
            return Err(DecodeError::Invalid("a string over the cap"));
        }
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| DecodeError::Invalid("a string that is not UTF-8"))
    }
    fn blob(&mut self, cap: usize) -> Result<Vec<u8>, DecodeError> {
        let n = self.u32()? as usize;
        if n > cap {
            return Err(DecodeError::Invalid("a blob over the cap"));
        }
        Ok(self.take(n)?.to_vec())
    }
    fn count(&mut self, min_elem_bytes: usize) -> Result<usize, DecodeError> {
        let n = self.u16()? as usize;
        if n > MAX_ENTRIES {
            return Err(DecodeError::Invalid("a list over the cap"));
        }
        if min_elem_bytes > 0 && n.saturating_mul(min_elem_bytes) > self.0.len() {
            return Err(DecodeError::Short);
        }
        Ok(n)
    }
    fn rest(&mut self) -> &'a [u8] {
        std::mem::take(&mut self.0)
    }
    fn finish(&self) -> Result<(), DecodeError> {
        if self.0.is_empty() { Ok(()) } else { Err(DecodeError::Trailing) }
    }
}

fn read_attack(r: &mut R) -> Result<Attack, DecodeError> {
    Ok(Attack {
        target: ClientId(r.u32()?),
        w12: r.u16()?,
        w14: r.u16()?,
        w08: r.u16()?,
        b5c: r.u8()?,
        w64: r.u16()?,
        damage: r.u16()?,
        b40: r.u32()?,
        b48: r.u32()?,
        b3a: r.u8()?,
    })
}

/// A frame read back. Refuses what [`encode`] does not write.
pub fn decode(frame: &[u8]) -> Result<Frame, DecodeError> {
    if frame.len() < 3 || &frame[..3] != PREFIX {
        return Err(DecodeError::Prefix);
    }
    let Some(&k) = frame.get(3) else { return Err(DecodeError::Short) };
    let mut r = R(&frame[4..]);
    let f = match k {
        kind::HELLO => {
            let protocol = r.u16()?;
            if protocol != PROTOCOL {
                // The rest of the layout may differ: say only which protocol it was.
                return Ok(Frame::Hello(Hello { protocol, join: JoinKind::Play, name: String::new(), build: String::new(), fingerprint: 0, password_hash: [0; 32], bic: Vec::new() }));
            }
            let join = match r.u8()? {
                1 => JoinKind::Download,
                2 => JoinKind::Play,
                _ => return Err(DecodeError::Invalid("a join kind other than 1 or 2")),
            };
            let name = r.str()?;
            let build = r.str()?;
            let fingerprint = r.u64()?;
            let pw: [u8; 32] = r.take(32)?.try_into().map_err(|_| DecodeError::Short)?;
            let bic = r.blob(MAX_BIC)?;
            Frame::Hello(Hello { protocol, join, name, build, fingerprint, password_hash: pw, bic })
        }
        kind::VERDICT => Frame::Verdict(Verdict { ok: r.bool()?, text: r.str()?, host_name: r.str()?, module: r.str()?, free_companions: r.u8()? }),
        kind::ASSIGN => Frame::Assign(Assign { creature: r.u32()?, host_creature: r.u32()?, module: r.str()? }),
        kind::MOVE => Frame::Move(GuestMove { seq: r.u32()?, position: r.vec3()?, facing: r.f32()?, running: r.bool()?, moving: r.bool()? }),
        kind::INPUT => {
            let body = r.rest().to_vec();
            if body.is_empty() {
                return Err(DecodeError::Short);
            }
            Frame::Input(body)
        }
        kind::REPLICA => {
            let tick = r.u32()?;
            let n = r.count(45)?;
            let mut creatures = Vec::with_capacity(n);
            for _ in 0..n {
                creatures.push(ReplicaEntry {
                    id: r.u32()?,
                    flags: r.u8()?,
                    position: r.vec3()?,
                    facing: r.f32()?,
                    motion_animation: r.u32()?,
                    object_animation: r.u32()?,
                    anim_serial: r.u32()?,
                    movement_state: r.i32()?,
                    current_hp: r.u32()?,
                    max_hp: r.u32()?,
                    bonus_hp: r.u32()?,
                });
            }
            let n = r.count(5)?;
            let mut doors = Vec::with_capacity(n);
            for _ in 0..n {
                doors.push(DoorState { id: r.u32()?, state: r.u8()? });
            }
            Frame::Replica(Replica { tick, creatures, doors })
        }
        kind::SPAWN => {
            let n = r.count(32)?;
            let mut list = Vec::with_capacity(n);
            for _ in 0..n {
                list.push(SpawnInfo { id: r.u32()?, template: r.str()?, tag: r.str()?, position: r.vec3()?, facing: r.f32()?, faction: r.u32()?, bic: r.blob(MAX_BIC)? });
            }
            Frame::Spawn(list)
        }
        kind::GONE => {
            let n = r.count(4)?;
            let mut ids = Vec::with_capacity(n);
            for _ in 0..n {
                ids.push(r.u32()?);
            }
            Frame::Gone(ids)
        }
        kind::COMBAT => {
            let mut c = Combat::default();
            for _ in 0..r.count(12)? {
                c.picks.push((r.u32()?, r.i32()?, r.u32()?));
            }
            for _ in 0..r.count(8)? {
                let attacker = r.u32()?;
                let animation = r.u16()?;
                let n = r.count(28)?;
                let mut attacks = Vec::with_capacity(n);
                for _ in 0..n {
                    attacks.push(read_attack(&mut r)?);
                }
                c.rounds.push(Round { attacker, animation, attacks });
            }
            for _ in 0..r.count(43)? {
                c.shots.push(Shot {
                    attacker: r.u32()?,
                    target: r.u32()?,
                    origin: r.vec3()?,
                    point: r.vec3()?,
                    travel: r.u32()?,
                    result: r.u8()?,
                    hand: r.u32()?,
                    ammunition: r.u8()?,
                    sniper: r.bool()?,
                    onward: r.u32()?,
                });
            }
            for _ in 0..r.count(9)? {
                c.notes.push((r.u32()?, r.u8()?, r.i32()?));
            }
            Frame::Combat(c)
        }
        kind::PAUSE => Frame::Pause(r.bool()?),
        kind::NOTICE => Frame::Notice(r.str()?),
        kind::TRAVEL => Frame::Travel(r.str()?),
        kind::PING => Frame::Ping { seq: r.u32()?, echo: r.bool()?, ms: r.u32()? },
        kind::BYE => Frame::Bye(r.str()?),
        other => return Err(DecodeError::Kind(other)),
    };
    r.finish()?;
    Ok(f)
}

/// Hard caps on save transfers to prevent OOM amplification from malicious BNXF announcements.
pub const MAX_SAVE_FILES: usize = 64;
/// Maximum cumulative announced size across all files in one save transfer (128 MiB; real KOTOR II
/// slots peak around 38.4 MiB).
pub const MAX_SAVE_TOTAL: u64 = 128 << 20;
/// Maximum forward gap beyond the current received length allowed in one out-of-order chunk (1 MiB)
/// so a tiny chunk at a huge offset cannot trigger large zero-filled allocations.
const MAX_CHUNK_GAP: usize = 1 << 20;

/// The save files a guest is receiving (BNXF pieces into whole files, BNXD the end), with strict
/// caps on file count, aggregate bytes, lazy buffer allocation, and non-overlapping interval checks.
#[derive(Debug, Default)]
pub struct SaveReceiver {
    files: Vec<(String, Vec<u8>, u32)>,
    announced_sizes: Vec<u32>,
    ranges: Vec<Vec<(u32, u32)>>,
    /// Bytes received so far and the sum of the announced sizes.
    pub received: u64,
    pub announced: u64,
    pub done: Option<u32>,
}

/// Inserts half-open interval `[start, end)` into a sorted disjoint interval list, merging
/// adjacent ranges and rejecting any overlap or duplicate.
fn insert_disjoint_range(ranges: &mut Vec<(u32, u32)>, start: u32, end: u32) -> Result<(), ()> {
    let idx = ranges.partition_point(|&(s, _)| s < start);
    if idx > 0 && ranges[idx - 1].1 > start {
        return Err(());
    }
    if idx < ranges.len() && ranges[idx].0 < end {
        return Err(());
    }
    let merge_prev = idx > 0 && ranges[idx - 1].1 == start;
    let merge_next = idx < ranges.len() && ranges[idx].0 == end;
    match (merge_prev, merge_next) {
        (true, true) => {
            ranges[idx - 1].1 = ranges[idx].1;
            ranges.remove(idx);
        }
        (true, false) => ranges[idx - 1].1 = end,
        (false, true) => ranges[idx].0 = start,
        (false, false) => ranges.insert(idx, (start, end)),
    }
    Ok(())
}

impl SaveReceiver {
    /// Clears all state for a new transfer (e.g. after an area transition or reconnect).
    pub fn reset(&mut self) {
        self.files.clear();
        self.announced_sizes.clear();
        self.ranges.clear();
        self.received = 0;
        self.announced = 0;
        self.done = None;
    }

    /// Deterministic SHA-256 digest of the received save bundle (files sorted case-insensitively
    /// by lowercase name, hashing name length, lowercase name, byte length, and file bytes).
    pub fn bundle_sha256(&self) -> [u8; 32] {
        let mut order: Vec<(String, &[u8])> = self.files.iter().map(|(n, b, _)| (n.to_ascii_lowercase(), b.as_slice())).collect();
        order.sort_by(|a, b| a.0.cmp(&b.0));
        let mut acc = Vec::new();
        acc.extend_from_slice(b"pr-coop-save-bundle-v1:");
        acc.extend_from_slice(&(order.len() as u32).to_le_bytes());
        for (name, bytes) in order {
            acc.extend_from_slice(&(name.len() as u32).to_le_bytes());
            acc.extend_from_slice(name.as_bytes());
            acc.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            acc.extend_from_slice(&sha256(bytes));
        }
        sha256(&acc)
    }

    /// One BNXF or BNXD frame; anything else is not the receiver's (false).
    pub fn frame(&mut self, frame: &[u8]) -> Result<bool, String> {
        use crate::bnx::{BnxKind, FrameClass, classify, small};
        match classify(frame) {
            FrameClass::Bnx(BnxKind::SaveChunk) => {
                if self.done.is_some() {
                    return Err("a save piece arrived after SaveDone".into());
                }
                let c = small::decode_save_chunk(frame).map_err(|e| format!("a save piece: {e:?}"))?;
                let name = String::from_utf8(c.name).map_err(|_| "a save file name that is not UTF-8".to_string())?;
                if !safe_name(&name) {
                    return Err(format!("a save file name {name:?} that is not a plain file name"));
                }
                if c.bytes.is_empty() && c.total > 0 {
                    return Err(format!("empty save piece for non-empty file {name:?}"));
                }
                let slot = match self.files.iter().position(|f| f.0.eq_ignore_ascii_case(&name)) {
                    Some(i) => {
                        if self.files[i].0 != name {
                            return Err(format!("case-colliding save file names {:?} and {:?}", self.files[i].0, name));
                        }
                        if c.total == 0 {
                            return Err(format!("duplicate empty save piece for {name:?}"));
                        }
                        i
                    }
                    None => {
                        if self.files.len() >= MAX_SAVE_FILES {
                            return Err(format!("save transfer exceeded {MAX_SAVE_FILES} files"));
                        }
                        let next_announced = self.announced.checked_add(u64::from(c.total)).ok_or_else(|| "save size overflow".to_string())?;
                        if next_announced > MAX_SAVE_TOTAL {
                            return Err(format!("save transfer announced {next_announced} bytes, over the {MAX_SAVE_TOTAL}-byte cap"));
                        }
                        self.files.push((name, Vec::with_capacity((c.total as usize).min(64 * 1024)), 0));
                        self.announced_sizes.push(c.total);
                        self.ranges.push(Vec::new());
                        self.announced = next_announced;
                        self.files.len() - 1
                    }
                };
                let expected = self.announced_sizes[slot];
                if expected != c.total {
                    return Err(format!("{} announced as {} bytes, then {}", self.files[slot].0, expected, c.total));
                }
                let start = c.offset;
                let len = u32::try_from(c.bytes.len()).map_err(|_| "save piece length overflow".to_string())?;
                let end = start.checked_add(len).ok_or_else(|| "save piece offset overflow".to_string())?;
                if end > expected {
                    return Err(format!("{} piece [{start}..{end}) exceeds announced {expected}", self.files[slot].0));
                }
                if len > 0 {
                    insert_disjoint_range(&mut self.ranges[slot], start, end)
                        .map_err(|()| format!("overlapping or duplicate save piece [{start}..{end}) for {}", self.files[slot].0))?;
                    let cur_len = self.files[slot].1.len();
                    let end_usize = end as usize;
                    if (start as usize) > cur_len.saturating_add(MAX_CHUNK_GAP) {
                        return Err(format!("save piece offset {start} jumps too far past {cur_len} for {}", self.files[slot].0));
                    }
                    if end_usize > cur_len {
                        self.files[slot].1.resize(end_usize, 0);
                    }
                    self.files[slot].1[start as usize..end_usize].copy_from_slice(&c.bytes);
                    self.files[slot].2 = self.files[slot].2.checked_add(len).ok_or_else(|| "file byte count overflow".to_string())?;
                    self.received = self.received.checked_add(u64::from(len)).ok_or_else(|| "received byte count overflow".to_string())?;
                }
                Ok(true)
            }
            FrameClass::Bnx(BnxKind::SaveDone) => {
                if self.done.is_some() {
                    return Err("duplicate SaveDone".into());
                }
                let n = small::decode_save_done(frame).map_err(|e| format!("the save's end: {e:?}"))?;
                if n as usize != self.files.len() {
                    return Err(format!("the host said {n} files and sent {}", self.files.len()));
                }
                for (slot, f) in self.files.iter().enumerate() {
                    let expected = self.announced_sizes[slot];
                    let complete = if expected == 0 {
                        f.1.is_empty() && f.2 == 0
                    } else {
                        f.1.len() == expected as usize && f.2 == expected && self.ranges[slot].as_slice() == [(0, expected)]
                    };
                    if !complete {
                        return Err(format!("{} arrived with {} of its {} bytes", f.0, f.2, expected));
                    }
                }
                self.done = Some(n);
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// The files, once the end has arrived.
    pub fn files(&self) -> &[(String, Vec<u8>, u32)] {
        &self.files
    }
}

/// Returns `true` for Windows reserved device base names (`CON`, `PRN`, `AUX`, `NUL`, `COM0-9`, `LPT0-9`).
fn is_windows_reserved_stem(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    let b = upper.as_bytes();
    b.len() == 4 && (b.starts_with(b"COM") || b.starts_with(b"LPT")) && b[3].is_ascii_digit()
}

/// A name that stays inside the folder it is written to and is safe on Windows NTFS.
pub fn safe_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 255 || name.starts_with('.') || name.ends_with('.') || name.contains("..") {
        return false;
    }
    if !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')) {
        return false;
    }
    let stem = name.split('.').next().unwrap_or("");
    if stem.is_empty() || is_windows_reserved_stem(stem) {
        return false;
    }
    let Some((_, ext)) = name.rsplit_once('.') else { return false };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "sav" | "res" | "tga" | "jpg" | "jpeg" | "ifo" | "utc" | "bic" | "png" | "json"
    )
}

/// The BNXF frames for one file (`chunk` bytes each, the last shorter) and nothing for an
/// empty file but one empty piece, so the guest still makes it.
pub fn save_file_frames(name: &str, bytes: &[u8], chunk: usize) -> Vec<Vec<u8>> {
    use crate::bnx::small::encode_save_chunk;
    let total = bytes.len() as u32;
    if bytes.is_empty() {
        return vec![encode_save_chunk(name.as_bytes(), 0, 0, &[])];
    }
    bytes.chunks(chunk.max(1)).enumerate().map(|(i, piece)| encode_save_chunk(name.as_bytes(), (i * chunk.max(1)) as u32, total, piece)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every() -> Vec<Frame> {
        vec![
            Frame::Hello(Hello { protocol: PROTOCOL, join: JoinKind::Download, name: "Jack".into(), build: "0.1.0".into(), fingerprint: 0x1234_5678_9abc_def0, password_hash: password_hash("sith123"), bic: Vec::new() }),
            Frame::Hello(Hello { protocol: PROTOCOL, join: JoinKind::Play, name: "Bao-Dur".into(), build: String::new(), fingerprint: 0, password_hash: [0; 32], bic: b"BIC V3.2test".to_vec() }),
            Frame::Verdict(Verdict { ok: false, text: "no free party member".into(), host_name: "Host".into(), module: "203tel".into(), free_companions: 0 }),
            Frame::Assign(Assign { creature: 0x81, host_creature: 0x7fff_ffff, module: "203tel".into() }),
            Frame::Move(GuestMove { seq: 7, position: [1.0, -2.5, 3.25], facing: 1.5, running: true, moving: false }),
            Frame::Input(vec![b'p', 6, 2, 1, 2, 3]),
            Frame::Replica(Replica {
                tick: 99,
                creatures: vec![ReplicaEntry { id: 5, flags: flag::DEAD | flag::PARTY, position: [0.5, 0.25, 0.0], facing: -1.0, motion_animation: 0x2710, object_animation: 0x2719, anim_serial: 3, movement_state: -1, current_hp: 12, max_hp: 30, bonus_hp: 0 }],
                doors: vec![DoorState { id: 9, state: 1 }, DoorState { id: 10, state: 0 }],
            }),
            Frame::Spawn(vec![
                SpawnInfo { id: 0x450, template: "n_darkjedi".into(), tag: "DarkJedi".into(), position: [1.0, 2.0, 3.0], facing: 90.0, faction: 1, bic: Vec::new() },
                SpawnInfo { id: 0x451, template: String::new(), tag: "pr_coop_p1".into(), position: [2.0, 3.0, 0.0], facing: 0.0, faction: 0, bic: b"BIC V3.2guest".to_vec() },
            ]),
            Frame::Gone(vec![1, 2, 3]),
            Frame::Combat(Combat {
                picks: vec![(5, 0x2719, 1500), (6, -1, 0)],
                rounds: vec![Round { attacker: 5, animation: 0x2719, attacks: vec![Attack { target: ClientId(0x8000_0006), w12: 1, w14: 2, w08: 3, b5c: 4, w64: 5, damage: 6, b40: 7, b48: 8, b3a: 9 }] }],
                shots: vec![Shot { attacker: 5, target: 6, origin: [0.0; 3], point: [1.0; 3], travel: 300, result: 1, hand: 0, ammunition: 2, sniper: false, onward: 0 }],
                notes: vec![(0x8000_0006, 0, 12)],
            }),
            Frame::Pause(true),
            Frame::Notice("The host is in a conversation.".into()),
            Frame::Travel("204tel".into()),
            Frame::Ping { seq: 3, echo: true, ms: 1234 },
            Frame::Bye("the host quit".into()),
        ]
    }

    #[test]
    fn every_frame_round_trips() {
        for f in every() {
            let bytes = encode(&f);
            assert!(is_coop(&bytes));
            assert_eq!(decode(&bytes), Ok(f.clone()), "{f:?}");
        }
    }

    #[test]
    fn every_cut_is_an_error_not_a_panic() {
        for f in every() {
            let bytes = encode(&f);
            for n in 0..bytes.len() {
                let cut = &bytes[..n];
                // Input takes the rest of the frame: a cut one is still an input when it keeps a byte.
                if matches!(f, Frame::Input(_)) && n > 4 {
                    continue;
                }
                assert!(decode(cut).is_err(), "{f:?} cut at {n} read as {:?}", decode(cut));
            }
            let mut long = bytes.clone();
            long.push(0);
            if !matches!(f, Frame::Input(_)) {
                assert_eq!(decode(&long), Err(DecodeError::Trailing), "{f:?}");
            }
        }
    }

    #[test]
    fn odd_bytes_never_panic() {
        let mut seed = 0x1234_5678u32;
        for _ in 0..20_000 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let len = (seed % 64) as usize;
            let mut v = b"PRC".to_vec();
            for i in 0..len {
                v.push((seed.rotate_left(i as u32 * 7) & 0xff) as u8);
            }
            let _ = decode(&v);
        }
        assert_eq!(decode(b"BNXH"), Err(DecodeError::Prefix));
        assert_eq!(decode(b"PRC?"), Err(DecodeError::Kind(b'?')));
    }

    #[test]
    fn another_protocol_is_read_far_enough_to_refuse() {
        let mut bytes = encode(&every()[0]);
        bytes[4] = 99;
        bytes[5] = 0;
        match decode(&bytes) {
            Ok(Frame::Hello(h)) => assert_eq!(h.protocol, 99),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_save_streams_and_reassembles() {
        let a: Vec<u8> = (0..10_000u32).map(|i| (i * 7) as u8).collect();
        let b = b"savenfo".to_vec();
        let mut frames = save_file_frames("SAVEGAME.sav", &a, 4096);
        frames.extend(save_file_frames("savenfo.res", &b, 4096));
        frames.extend(save_file_frames("empty.res", &[], 4096));
        frames.push(crate::bnx::small::encode_save_done(3));
        let mut r = SaveReceiver::default();
        for f in &frames {
            assert_eq!(r.frame(f), Ok(true));
        }
        assert_eq!(r.done, Some(3));
        assert_eq!(r.files().len(), 3);
        assert_eq!(r.files()[0].1, a);
        assert_eq!(r.files()[1].1, b);
        assert!(r.files()[2].1.is_empty());
        assert_eq!(r.received, (a.len() + b.len()) as u64);
        assert_eq!(r.frame(&encode(&Frame::Pause(true))), Ok(false));
    }

    #[test]
    fn a_save_with_a_missing_piece_or_a_bad_name_is_refused() {
        let a = vec![1u8; 9000];
        let mut frames = save_file_frames("SAVEGAME.sav", &a, 4096);
        frames.remove(1);
        let mut r = SaveReceiver::default();
        for f in &frames {
            r.frame(f).unwrap();
        }
        assert!(r.frame(&crate::bnx::small::encode_save_done(1)).is_err());
        let mut r = SaveReceiver::default();
        assert!(r.frame(&save_file_frames("../evil.exe", b"x", 10)[0]).is_err());
        assert!(r.frame(&save_file_frames("C:\\evil", b"x", 10)[0]).is_err());
        assert!(r.frame(&save_file_frames(".hidden", b"x", 10)[0]).is_err());
        assert!(r.frame(&save_file_frames("CON.sav", b"x", 10)[0]).is_err());
        assert!(r.frame(&save_file_frames("nul.res", b"x", 10)[0]).is_err());
        assert!(r.frame(&save_file_frames("COM1.sav", b"x", 10)[0]).is_err());
        assert!(r.frame(&save_file_frames("payload.exe", b"x", 10)[0]).is_err());
        assert!(r.frame(&save_file_frames("file.res.", b"x", 10)[0]).is_err());
    }

    #[test]
    fn save_receiver_blocks_oom_duplicates_case_collisions_and_late_chunks() {
        use crate::bnx::small::{encode_save_chunk, encode_save_done};
        // OOM DoS: announcing > MAX_SAVE_TOTAL across files fails immediately before allocating.
        let mut r = SaveReceiver::default();
        assert!(r.frame(&encode_save_chunk(b"a.sav", 0, (MAX_SAVE_TOTAL as u32) + 1, b"x")).is_err());
        // Huge offset jump in a single file is rejected with zero huge allocation.
        let mut r = SaveReceiver::default();
        assert!(r.frame(&encode_save_chunk(b"a.sav", 2 << 20, 4 << 20, b"x")).is_err());
        // Too many files rejected at MAX_SAVE_FILES.
        let mut r = SaveReceiver::default();
        for i in 0..MAX_SAVE_FILES {
            let name = format!("f{i}.res");
            assert_eq!(r.frame(&encode_save_chunk(name.as_bytes(), 0, 1, b"a")), Ok(true));
        }
        assert!(r.frame(&encode_save_chunk(b"overflow.res", 0, 1, b"a")).is_err());
        // Duplicate/overlapping chunk rejected instead of passing SaveDone with zeroed hole.
        let mut r = SaveReceiver::default();
        let c0 = encode_save_chunk(b"SAVEGAME.sav", 0, 8, b"abcd");
        assert_eq!(r.frame(&c0), Ok(true));
        assert!(r.frame(&c0).is_err());
        assert!(r.frame(&encode_save_chunk(b"SAVEGAME.sav", 2, 8, b"cdef")).is_err());
        // Case-colliding NTFS filename rejected.
        assert!(r.frame(&encode_save_chunk(b"savegame.sav", 4, 8, b"efgh")).is_err());
        // Finishing cleanly and rejecting late chunks after SaveDone.
        assert_eq!(r.frame(&encode_save_chunk(b"SAVEGAME.sav", 4, 8, b"efgh")), Ok(true));
        assert_eq!(r.frame(&encode_save_done(1)), Ok(true));
        assert_ne!(r.bundle_sha256(), [0; 32]);
        assert!(r.frame(&encode_save_chunk(b"late.res", 0, 1, b"z")).is_err());
        r.reset();
        assert!(r.files().is_empty() && r.done.is_none());
    }

    #[test]
    fn decode_rejects_non_finite_floats_and_truncated_counts() {
        let mut bad_move = encode(&Frame::Move(GuestMove { seq: 1, position: [0.0; 3], facing: 0.0, running: false, moving: false }));
        bad_move[8..12].copy_from_slice(&f32::NAN.to_bits().to_le_bytes());
        assert!(matches!(decode(&bad_move), Err(DecodeError::Invalid(_))));
        bad_move[8..12].copy_from_slice(&f32::INFINITY.to_bits().to_le_bytes());
        assert!(matches!(decode(&bad_move), Err(DecodeError::Invalid(_))));
        // Truncated count claiming 4096 entries in a 10-byte frame fails cleanly without huge alloc.
        let mut trunc_replica = b"PRCR".to_vec();
        trunc_replica.extend_from_slice(&1u32.to_le_bytes());
        trunc_replica.extend_from_slice(&4096u16.to_le_bytes());
        assert_eq!(decode(&trunc_replica), Err(DecodeError::Short));
    }

    #[test]
    fn sha256_matches_nist_vectors_and_password_hash_is_domain_separated() {
        let hex = |d: [u8; 32]| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(
            hex(sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(password_hash(""), [0u8; 32]);
        let a = password_hash("kotor2");
        let b = password_hash("kotor2");
        let c = password_hash("kotor1");
        assert!(constant_time_eq(&a, &b));
        assert!(!constant_time_eq(&a, &c));
        assert_ne!(a, sha256(b"kotor2"));
    }

    #[test]
    fn lobby_beacon_and_query_round_trip_and_refuse_cuts() {
        let q = encode_query();
        assert!(is_query(&q));
        assert!(!is_query(b"PRCB"));
        let b = LobbyBeacon {
            protocol: PROTOCOL,
            lobby_id: 0xdead_beef_cafe_1234,
            tcp_port: DEFAULT_PORT,
            players: 2,
            max_players: 3,
            has_password: true,
            hotjoin: true,
            fingerprint: 0x1122_3344_5566_7788,
            lobby_name: "Ebon Hawk Run".into(),
            host_name: "Exile".into(),
            module: "001ebo".into(),
            build: "redemption 0.1.0".into(),
        };
        let bytes = encode_beacon(&b);
        assert_eq!(decode_beacon(&bytes), Ok(b.clone()));
        for n in 0..bytes.len() {
            assert!(decode_beacon(&bytes[..n]).is_err(), "cut at {n}");
        }
        let mut long = bytes.clone();
        long.push(0);
        assert_eq!(decode_beacon(&long), Err(DecodeError::Trailing));
    }
}
