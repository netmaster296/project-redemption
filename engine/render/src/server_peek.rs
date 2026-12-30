//! The direct reads the game's client makes of the server ( section 3, "ServerPeek"; plan 3's
//! rc-render-client). the game's client is fed by the server's messages for the world it draws, and reads the server
//! directly where its handlers do: `CSWCCreature::GetServerCreature`, `CSWCDoor::GetServerDoor`
//! `CSWCPlaceable::GetServerPlaceable`, `CServerExoApp::GetPlaceableByGameObjectID`. Each such read the
//! render client's handlers make is one method here, so counting the methods is counting the client's coupling to the
//! server. In single player the trait is answered over the simulation's runner ([`RunnerPeek`]); a co-op guest
//! without the engine answers it from its replica.
//!
//! Wave 1 also reads the creature to dress (the look the scene builds a creature with) here, because the engine takes it
//! from the 'P' record, which is wave 2's: that read is **not** the game's and goes away with wave 2.

use tsl_net::client::object_host::ServerPlaceable;
use tsl_sim::Thing;
use tsl_sim::script::Runner;
use tsl_world::ObjectId;

/// What the render client asks of the server. Every id is the server's (bit 31 clear).
pub trait ServerPeek {
    /// The creature the scene dresses (body, head, wielded items: dress.rs over it) until wave 2 applies the 'P'
    /// record. Not a read of the game's: wave 1's deviation.
    fn creature_to_dress(&self, id: u32) -> Option<tsl_world::Creature>;
    /// `CSWCCreature::GetServerCreature` is not null: the server still has the creature. The creature's
    /// 'D' handler asks it.
    fn server_creature(&self, id: u32) -> bool;
    fn door_tint(&self, id: u32) -> Option<(u8, u32)>;
    fn placeable_tint(&self, id: u32) -> Option<(u8, u32)>;
    fn server_placeable(&self, id: u32) -> Option<ServerPlaceable>;
    /// The object's tag, **for the log lines only** (the game's client learns a creature's tag from 'U' 0x10000, wave
    /// 3): not a read of the game's, and nothing the client does depends on it.
    fn log_tag(&self, id: u32) -> Option<String>;
    /// What the client's dressing of a creature by its 'P' record (client_appearance.rs, wave 2) reads beyond the
    /// record: the server creature's tag (`GetServerCreature` : head-item rule and
    /// SetAppearanceAlignment read it, the game's own direct reads), and what the client creature's stats hold
    /// that the creature's 'U' brings (wave 3): GoodEvil (SetAppearanceAlignment's argument, the Gob's highlight), the
    /// racial type, Hologram, feat 207 (UpdateWeaponClass's unarmed style). None without a server creature. By default
    /// from `creature_to_dress`.
    fn creature_stats(&self, id: u32) -> Option<CreatureStats> {
        self.creature_to_dress(id).map(|c| CreatureStats::of(&c))
    }
    /// `CServerExoApp::ComputeHeight(area + 0x110, point, 1)`: the height of the walkmesh under the point, which
    /// the client item's dispatch table reads from the server directly. None without a server area
    /// (the default).
    fn ground_height(&self, _point: [f32; 3]) -> Option<f32> {
        None
    }
    /// The server object's authoritative `TemplateResRef` (e.g. `"pr_dist_rift"`, `"pr_holonet_kiosk"`,
    /// `"pr_ring_screen"`, `"pr_swoop_paddock"`) when non-empty. Used so `--client messages` populates
    /// `Placed::template` with the true template resref at `'A'` creation time instead of object `tag`.
    fn template_resref(&self, _id: u32) -> Option<String> {
        None
    }
}

/// [`ServerPeek::creature_stats`]: what the dressing reads of a creature beyond its 'P' record.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreatureStats {
    /// The server creature's tag, up to its NUL.
    pub tag: Vec<u8>,
    pub good_evil: u16,
    pub race: u16,
    pub hologram: bool,
    /// Feat 207 (the unarmed style).
    pub unarmed_style: bool,
}

impl CreatureStats {
    pub fn of(c: &tsl_world::Creature) -> CreatureStats {
        let tag = &c.object.tag;
        CreatureStats {
            tag: tag[..tag.iter().position(|&b| b == 0).unwrap_or(tag.len())].to_vec(),
            good_evil: c.stats.good_evil,
            race: c.stats.race,
            hologram: c.hologram != 0,
            unarmed_style: c.stats.rules.has_feat(207),
        }
    }
}

/// No server: every read answers nothing (a test, or a client whose server is elsewhere).
pub struct NoPeek;

impl ServerPeek for NoPeek {
    fn creature_to_dress(&self, _id: u32) -> Option<tsl_world::Creature> {
        None
    }
    fn server_creature(&self, _id: u32) -> bool {
        false
    }
    fn door_tint(&self, _id: u32) -> Option<(u8, u32)> {
        None
    }
    fn placeable_tint(&self, _id: u32) -> Option<(u8, u32)> {
        None
    }
    fn server_placeable(&self, _id: u32) -> Option<ServerPlaceable> {
        None
    }
    fn log_tag(&self, _id: u32) -> Option<String> {
        None
    }
}

/// The server of player 0: the simulation's current area (`runner.server.area`).
pub struct RunnerPeek<'a> {
    pub runner: &'a Runner,
}

impl<'a> RunnerPeek<'a> {
    pub fn new(runner: &'a Runner) -> RunnerPeek<'a> {
        RunnerPeek { runner }
    }

    fn thing(&self, id: u32) -> Option<&Thing> {
        self.runner.server.area.as_ref()?.get(ObjectId(id & 0x7fff_ffff))
    }
}

impl ServerPeek for RunnerPeek<'_> {
    fn creature_to_dress(&self, id: u32) -> Option<tsl_world::Creature> {
        match self.thing(id)? {
            Thing::Creature(c) => Some(c.data.clone()),
            _ => None,
        }
    }

    fn server_creature(&self, id: u32) -> bool {
        matches!(self.thing(id), Some(Thing::Creature(_)))
    }

    fn door_tint(&self, id: u32) -> Option<(u8, u32)> {
        match self.thing(id)? {
            Thing::Door(d) => Some((d.use_tweak_color, d.tweak_color)),
            _ => None,
        }
    }

    fn placeable_tint(&self, id: u32) -> Option<(u8, u32)> {
        match self.thing(id)? {
            Thing::Placeable(p) => Some((p.use_tweak_color, p.tweak_color)),
            _ => None,
        }
    }

    fn server_placeable(&self, id: u32) -> Option<ServerPlaceable> {
        match self.thing(id)? {
            Thing::Placeable(p) => Some(ServerPlaceable { f498: p.is_body_bag, f49c: 0, creature: 0, has_creature: p.is_corpse }),
            _ => None,
        }
    }

    fn log_tag(&self, id: u32) -> Option<String> {
        self.thing(id).map(|t| String::from_utf8_lossy(&t.object().tag).into_owned())
    }

    fn creature_stats(&self, id: u32) -> Option<CreatureStats> {
        match self.thing(id)? {
            Thing::Creature(c) => Some(CreatureStats::of(&c.data)),
            _ => None,
        }
    }

    fn ground_height(&self, point: [f32; 3]) -> Option<f32> {
        self.runner.server.area.as_ref()?;
        Some(self.runner.compute_height(point))
    }

    fn template_resref(&self, id: u32) -> Option<String> {
        match self.thing(id)? {
            Thing::Placeable(p) => {
                let end = p.template.iter().position(|&b| b == 0).unwrap_or(p.template.len());
                let tpl = std::str::from_utf8(&p.template[..end]).ok()?.trim();
                (!tpl.is_empty()).then(|| tpl.to_string())
            }
            _ => None,
        }
    }
}
