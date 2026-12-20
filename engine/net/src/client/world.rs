//! tsl-net/src/client/world.rs
// Inside tsl-net: `crate::` paths. The ids are `crate::ids` (section 1); other crates reach them
// as `tsl_net::ids`.
use crate::area::ClientArea;
use crate::cc::CcData;
use crate::ids::{ClientId, PlayerId, ServerId};
use crate::players::Entry as PlayerEntry;
use crate::toserver::Decline;
use crate::update::{Appearance, CreateBody, CreatureAnimation, CreatureFields, Lockable, Path, UpdateObject, Vfx};

/// What an apply method did: Ok, or the reason it left the message to the game (`Left`: not
/// implemented here, `Refused`: the game would read outside the frame or crash). The same type as
/// `toserver` uses.
pub type Applied = Result<(), Decline>;

fn left(what: &'static str) -> Applied {
    Err(Decline::Left(what))
}

/// A server message nobody has decoded yet: major, minor and the body after the three header
/// bytes. A message gets its own typed method (and decoder) when its wave-3 step lands; until
/// then it reaches `ClientWorld::other`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Undecoded {
    pub major: u8,
    pub minor: u8,
    pub body: Vec<u8>,
}

// --- decoded forms whose decoders do not exist yet. Each is a plain struct of the decoded
// --- fields (ids as ClientId); the package that writes the decoder fills it in. -------------

/// Majors 1, 2: ServerStatus, Login.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusMessage {
    pub minor: u8,
    pub body: Vec<u8>,
}
/// Major 3: Module (module info, start, pause state, time).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleMessage {
    pub minor: u8,
    pub body: Vec<u8>,
}
/// Major 0xe: Party (the client party's add, remove, leader).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyMessage {
    pub minor: u8,
    pub body: Vec<u8>,
}
/// Major 0x12 (ClientSideMessage, the CC messages) in `tsl_net::cc` terms.
#[derive(Clone, Debug, PartialEq)]
pub struct CcMessage {
    pub kind: u8,
    pub data: CcData,
}
/// The 'G' records of major 5 (inventory, equip slots, repositories).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryRecord {
    pub owner: ClientId,
    pub body: Vec<u8>,
}
/// The 'I' record of major 5 (the player's sheet, feats, powers, quickbar).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerRecord {
    pub creature: ClientId,
    pub mask: u32,
    pub body: Vec<u8>,
}
/// A 'D' record: an object leaves the player's world.
///
/// `fields` are the values the type's handler reads after the id, in the wire's order and as
/// sent (a BOOL as its DWORD, a BYTE widened), the rest 0:
/// - 5: `[BOOL instant, BOOL hidden, DWORD, BOOL dead]` (`CreatureDelete`'s fields)
/// - 9: `[BOOL instant, BOOL hidden, DWORD, 0]` (`PlaceableDelete`'s)
/// - 6: `[BOOL, 0, 0, 0]`
/// - 7: `[BYTE, 0, 0, 0]`
/// - 10 and 0xb: all 0 (the id only).
///
/// The first BOOL of a creature's, item's and placeable's is what `stages::delete_record` and
/// `single_record` differ in (1, or 0 for an object still in the player's area). An object type
/// the dispatcher does not know has the id
/// `ClientId::INVALID` and all fields 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deletion {
    pub object_type: u8,
    pub id: ClientId,
    pub fields: [u32; 4],
}
/// The player list (major 0xa): the whole list, one added, one removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerListMessage {
    All(Vec<PlayerEntry>),
    Add(PlayerEntry),
    Delete(PlayerId),
}

/// Session: status, login, module, area.
pub trait SessionApply {
    /// Majors 1 and 2.
    fn status(&mut self, _m: &StatusMessage) -> Applied {
        left("status")
    }
    /// Major 3.
    fn module(&mut self, _m: &ModuleMessage) -> Applied {
        left("module")
    }
    /// 4/1: the area the player is placed in (load screen, position, facing, the area's lists).
    fn client_area(&mut self, _a: &ClientArea) -> Applied {
        left("client area")
    }
    fn unload_module(&mut self) -> Applied {
        left("unload module")
    }
}

/// Players, party and control.
pub trait PlayerApply {
    /// Major 0xa.
    fn player_list(&mut self, _m: &PlayerListMessage) -> Applied {
        left("player list")
    }
    /// Major 0xe.
    fn party(&mut self, _m: &PartyMessage) -> Applied {
        left("party")
    }
    /// 5/2 ObjControl: the object the
    /// player now controls, or OBJECT_INVALID (`ClientId::INVALID`) when it controls none (the
    /// module unload sends that). The id is the wire's. Applied only for a frame whose body is
    /// exactly that id, as the game's dispatcher does (`decode_object_control`).
    fn object_control(&mut self, _id: ClientId) -> Applied {
        left("object control")
    }
}

/// Objects, major 5: 'A' create, 'U' update, 'D' delete, 'P' appearance.
pub trait ObjectApply {
    /// An 'A' record: the object appears in the client's array.
    fn create_object(&mut self, _id: ClientId, _object_type: u8, _body: &CreateBody) -> Applied {
        left("create")
    }
    /// A 'D' record.
    fn delete_object(&mut self, _d: &Deletion) -> Applied {
        left("delete")
    }
    /// The 'W' record: stage `stage` of `stages` of this frame's update (the writer's trailer
    /// the game's reads these two bytes). Declines by default: the game's handler also
    /// drives the load steps, UpdateScreen, StopMenuMusic and the loading screen, and finishes the
    /// load when `stage == stages`, which an implementation that returns `Ok` takes over.
    fn end_of_update(&mut self, _stage: u8, _stages: u8) -> Applied {
        left("end of update")
    }

    /// True when this implementation has every method that the bits of `mask` need: the bits
    /// 0x1 and 0x2 need `place`, 0x4 `animate`, 0x8 `effects`, 0x10 `lockable`, 0x20 `portrait`, the
    /// field bits `creature_fields`. The default says no. An implementation that overrides any of
    /// those methods overrides this too (a test in each implementation's crate checks the pair).
    fn supports(&self, _mask: u32) -> bool {
        false
    }

    /// **Order is the wire order** of `update::update_object`: 0x1, 0x2, 0x20 (before 0x4 on the
    /// wire), 0x4, 0x8, 0x10, then the field bits, so a shadow comparing writes in order sees what
    /// the game's reader does. (`creature_fields` applies its bits in the writer's order, which is
    /// not numeric: 0x40, 0x100, 0x40000, 0x200, 0x400, 0x80000, 0x10000, 0x4000.)
    fn update_object(&mut self, u: &UpdateObject) -> Applied {
        if !self.supports(u.mask) {
            return left("update record");
        }
        let id = u.id;
        let mut result = Ok(());
        let mut keep = |r: Applied| {
            if result.is_ok() {
                result = r;
            }
        };
        if u.mask & 0x3 != 0 {
            let position = (u.mask & 0x1 != 0).then_some(u.position);
            let orientation = (u.mask & 0x2 != 0).then_some((u.orientation, u.orientation_target));
            keep(self.place(id, position, orientation));
        }
        if u.mask & 0x20 != 0 {
            keep(self.portrait(id, u.portrait, &u.portrait_resref));
        }
        if u.mask & 0x4 != 0 {
            keep(self.animate(id, u.animation, u.anim_speed, u.creature_animation.as_ref(), &u.path));
        }
        if u.mask & 0x8 != 0 {
            keep(self.effects(id, &u.effects));
        }
        if u.mask & 0x10 != 0 {
            keep(self.lockable(id, &u.lockable));
        }
        // 0x40 AI state, 0x100 floats, 0x200 tile, 0x400 hit points, 0x800 damage level,
        // 0x1000 class block, 0x4000 party, 0x8000 visibility, 0x10000 names, 0x20000 detect,
        // 0x40000 area, 0x80000 Force points.
        const FIELDS: u32 = 0x40 | 0x100 | 0x200 | 0x400 | 0x800 | 0x1000 | 0x4000 | 0x8000 | 0x10000 | 0x20000 | 0x40000 | 0x80000;
        if u.mask & FIELDS != 0 {
            keep(self.creature_fields(id, u.mask & FIELDS, &u.creature));
        }
        result
    }

    /// Mask 0x1 and 0x2: position, and orientation with the object it keeps facing (a `ClientId`
    /// in the wire form, like every id inside the decoded structs).
    fn place(&mut self, _id: ClientId, _position: Option<[u32; 3]>, _orientation: Option<([u32; 3], Option<ClientId>)>) -> Applied {
        left("place")
    }
    /// Mask 0x4: the animation number and speed (the bits of the float), for a creature its
    /// combat round's attacks and current action, and its path.
    fn animate(&mut self, _id: ClientId, _animation: u16, _speed: u32, _creature: Option<&CreatureAnimation>, _path: &Path) -> Applied {
        left("animate")
    }
    /// Mask 0x8: effects added ('A') and removed ('D'), as the writer's delta lists them.
    fn effects(&mut self, _id: ClientId, _delta: &[(u8, Vfx)]) -> Applied {
        left("effects")
    }
    /// Mask 0x10: a trigger's, door's or placeable's trap, lock and hostility flags.
    fn lockable(&mut self, _id: ClientId, _l: &Lockable) -> Applied {
        left("lockable")
    }
    /// Mask 0x20.
    fn portrait(&mut self, _id: ClientId, _portrait: u16, _resref: &[u8; 16]) -> Applied {
        left("portrait")
    }
    /// The remaining bits; `mask` says which fields of `f` were sent.
    fn creature_fields(&mut self, _id: ClientId, _mask: u32, _f: &CreatureFields) -> Applied {
        left("creature fields")
    }

    /// A 'P' record: the creature's appearance and, when sent, its equipment (the 'A'/'D' equip
    /// records inside `a.equipment`).
    fn appearance(&mut self, _id: ClientId, _a: &Appearance) -> Applied {
        left("appearance")
    }
}

/// Inventory and items.
pub trait ItemApply {
    /// A 'G' record.
    fn inventory_record(&mut self, _r: &InventoryRecord) -> Applied {
        left("inventory record")
    }
    /// An 'I' record.
    fn player_record(&mut self, _r: &PlayerRecord) -> Applied {
        left("player record")
    }
    /// Majors 0xc, 0xd, 0x18, 0x19 (inventory replies, the inventory GUI, item properties,
    /// container opening) until each has its own method.
    fn item_message(&mut self, _m: &Undecoded) -> Applied {
        left("item message")
    }
}

/// Feedback, chat and the GUI messages.
pub trait FeedbackApply {
    /// Major 0x12: combat feedback, floaty text, the combat log.
    fn feedback(&mut self, _m: &CcMessage) -> Applied {
        left("feedback")
    }
    /// Major 0x12's text cases (`cc_text`): the calls the handler makes to set the TLK tokens, resolve strings and
    /// hand the message to the in-game GUI, in its order. Declines by default (the game's handler runs).
    fn cc_steps(&mut self, _steps: &[crate::client::cc_text::CcStep]) -> Applied {
        left("cc text")
    }
    /// Major 9, chat.
    fn chat(&mut self, _m: &Undecoded) -> Applied {
        left("chat")
    }
    /// Majors 0x13 (combat round), 0x14 (dialog), 0x15, 0x1b, 0x1c (journal), 0x1d, 0x1e, 0x20,
    /// 0x24 (GUI panels) until each has its own method.
    fn gui(&mut self, _m: &Undecoded) -> Applied {
        left("gui")
    }
}

/// Sound, one-shot effects and projectiles.
pub trait SoundApply {
    /// Majors 0x17 and 0x28: sound objects and ambient sound.
    fn sound(&mut self, _m: &Undecoded) -> Applied {
        left("sound")
    }
    /// 5/3 one-shot visual effects and major 0x22 projectiles.
    fn visual(&mut self, _m: &Undecoded) -> Applied {
        left("visual")
    }
}

/// Our host-to-guest frames that the **game's thread** applies. Not here: the kinds the registry
/// marks `reader (tap)` (BNXF, BNXD, BNXM, and BNXH's verdict), which are consumed on the transport's
/// reading thread by `Tapped`'s hook, so BNXM has no `BnxApply` method. The methods that take
/// `&[u8]` are the seven codecs not yet moved to tsl-session (section 4's work item); each takes
/// its decoded struct in the commit that moves it. BNXA carries a **server** id (registry).
pub trait BnxApply {
    /// BNXK.
    fn sources(&mut self, _frame: &[u8]) -> Applied {
        left("sources")
    }
    /// BNXA: the guest now controls this creature (the raw server-form id; check `is_object`).
    fn assign_control(&mut self, _creature: ServerId) -> Applied {
        left("assign control")
    }
    /// BNXI.
    fn party_inventory(&mut self, _frame: &[u8]) -> Applied {
        left("party inventory")
    }
    /// BNXT.
    fn talk(&mut self, _frame: &[u8]) -> Applied {
        left("talk")
    }
    /// BNXU: values for the replica.
    fn replica_values(&mut self, _frame: &[u8]) -> Applied {
        left("replica values")
    }
    /// BNXL answered.
    fn pong(&mut self, _frame: &[u8]) -> Applied {
        left("pong")
    }
}

/// The guest's client, as the host's decoded messages meet it.
pub trait ClientWorld: SessionApply + PlayerApply + ObjectApply + ItemApply + FeedbackApply + SoundApply + BnxApply {
    /// Anything without a typed method yet. Declined by default, which is the game's handler.
    fn other(&mut self, _m: &Undecoded) -> Applied {
        left("other")
    }

    /// A frame the client sends toward the server (the area-loaded 4/3 after `client_area`, a
    /// reply to a status): handed to `Transport::send(PlayerId::HOST, ..)` by the session. The
    /// writers are tsl-net's `toserver::client`.
    fn reply(&mut self, frame: Vec<u8>);

    /// Called once per game frame after the session has applied everything that arrived (the
    /// beginning and end of the inbox). The guest's per-frame work has its home here
    /// (`coop_inventory::guest_frame`, `guest_lead_check`, `EXPECTED_LEAD`). Default: nothing
    /// (a no-op is right here, because it declines no message). `now_ms` is the session's clock
    /// so the sim can drive it; the runtime passes the game's.
    fn frame_end(&mut self, _now_ms: u64) {}
}
