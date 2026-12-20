//! CSWSObject's own fields (0x268 bytes) and the functions on them, as the game does them:
//! the constructor and destructor, the position, orientation and area setters
//! the dirty flags, the hit points and the damage level, the damage immunities, the looping visuals
//! and the effects' bookkeeping, the last hostile actor, the fade times, the client object, the
//! portrait, ReportOverflow and the base class's small virtuals.
//!
//! The object is [`SwsObject`]: every field the constructor writes, typed at its width (floats as
//! their bits), named by its offset where nothing in the engine names it; the containers it points at
//! are held by value (the action queue, the arrays, the strings, the two blocks it allocates). What a
//! function asks of the game beyond the object (a virtual another class overrides, the object table
//! the client) goes through a trait stated in the game's terms, each call where the engine makes it.

use std::collections::VecDeque;

use tsl_world::Loc;

use crate::actions::{ActionNode, Groups, destroy_node};
use crate::exo_array::ExoArray;
use crate::game_object_array::{GameObjectArray, OutOfTable};

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// CSWSObject's dispatch table.
pub const VTABLE: u32 = 0x0099_450c;
/// CGameObject's dispatch table (the constructor's first, and the destructor's last).
pub const GAME_OBJECT_VTABLE: u32 = 0x0099_2fcc;

pub mod kind {
    pub const CREATURE: u8 = 5;
    pub const PLACEABLE: u8 = 9;
    pub const AREA_OF_EFFECT: u8 = 11;
}

const ONE: u32 = 0x3f80_0000;

/// A looping visual effect entry (a 0xc-byte block: the visual's word +0, the target +4
/// a byte +8; the rest is the block's leftovers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoopingVisual {
    pub visual: u16,
    pub target: u32,
    pub flag: u8,
}

/// The fields the constructor leaves as the heap block had them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Leftovers {
    /// The dirty flag dword before the constructor's memset (SetOrientation ORs into it).
    pub dirty: u32,
    pub words: [u32; 19],
}

/// The offsets of `Leftovers::words`.
pub const LEFT_UNWRITTEN: [u16; 19] = [0x38, 0x3c, 0x48, 0x4c, 0x68, 0x6c, 0x80, 0x84, 0x88, 0xac, 0xb0, 0xb4, 0xb8, 0xd0, 0xd4, 0x1a4, 0x1bc, 0x1ec, 0x23c];

/// A CSWSObject.
#[derive(Clone, Debug, PartialEq)]
pub struct SwsObject<S> {
    /// +0: the class's dispatch table.
    pub vtable: u32,
    /// +4 (CGameObject): the object id.
    pub id: u32,
    /// +8 (CGameObject): the object type.
    pub kind: u8,
    /// : the object's localized name (CExoLocString; GetLastName answers its address).
    pub name: Loc,
    pub groups: Groups,
    /// : the tag.
    pub tag: Vec<u8>,
    pub portrait: [u8; 16],
    /// : the portraits.2da row (0xffff: none).
    pub portrait_id: u16,
    /// : an object the destructor deletes through its dispatch table (0 after the constructor).
    pub owned: u32,
    pub f40: u32,
    pub f44: u32,
    /// : what ResumeDialog's action (0x20) clears.
    pub f50: u32,
    pub f54: u32,
    pub f58: u32,
    pub f5c: u32,
    pub f60: u32,
    pub f64: u32,
    pub f68: u32,
    pub f70: u32,
    pub f74: u32,
    pub f78: u32,
    pub f7c: u8,
    /// : the type of the action running (RunActions'; not the constructor's).
    pub f84: u32,
    pub f8c: u32,
    /// : the area's object id.
    pub area: u32,
    /// : the position (float bits).
    pub position: [u32; 3],
    /// : the orientation (float bits).
    pub orientation: [u32; 3],
    /// : a float.
    pub fbc: u32,
    pub head_started: (u32, u32),
    pub made_at: (u32, u32),
    /// : the animation (SetAnimation's).
    pub animation: u32,
    /// : the animation speed (a float).
    pub animation_speed: u32,
    pub current_hp: u32,
    pub max_hp: u32,
    pub bonus_hp: u32,
    /// : it takes commands (Commandable).
    pub commandable: u32,
    pub ff0: u32,
    pub ff4: u32,
    pub ff8: u32,
    /// : plot.
    pub plot: u32,
    /// : the action queue.
    pub actions: VecDeque<ActionNode<S>>,
    /// : the CSWSScriptVarTable's array header and (the variables are the
    /// globals package's; the constructor leaves them empty).
    pub script_vars: ExoArray<u32>,
    pub f110: u32,
    pub sw_vars: ([u32; 5], [u8; 0x20]),
    /// : the effects (the world's handles).
    pub effects: ExoArray<u32>,
    /// : the looping visual effects.
    pub looping_visuals: ExoArray<LoopingVisual>,
    /// : the objects this one's effects are on.
    pub effects_on: ExoArray<u32>,
    /// : only visual and icon effects applied since it was cleared.
    pub only_visuals: u32,
    pub f170: u32,
    pub f178: u32,
    /// : the last hostile actor (SetLastHostileActor).
    pub last_hostile: u32,
    pub f180: u32,
    pub f184: u32,
    pub f188: u32,
    pub last_damage: Option<[i32; 15]>,
    pub f190: u16,
    pub f192: u8,
    pub f194: u32,
    pub f198: u32,
    pub f19c: u32,
    pub f1a0: u32,
    /// : a CExoString.
    pub s1a8: Vec<u8>,
    /// : the listen patterns (handles of the 0x20-byte entries).
    pub patterns: ExoArray<u32>,
    /// : Listening.
    pub listening: u32,
    /// : the matched expression strings.
    pub matched: ExoArray<u32>,
    /// : the 15-byte block of damage immunities per damage type's bit.
    pub immunities: Option<[i8; 15]>,
    pub f1d4: [u32; 3],
    pub f1e0: u32,
    pub f1e4: u32,
    pub f1e8: u8,
    pub f1f0: u32,
    pub f1f4: u32,
    pub f1f8: u8,
    /// (an area of effect's MetaMagicType).
    pub f1f9: u8,
    pub f1fc: u32,
    pub f200: u32,
    pub f204: u32,
    pub f208: u32,
    /// : the node RunActions is running.
    pub running_node: u32,
    pub f210: u16,
    pub f214: u32,
    /// : a door's opening takes two runs.
    pub f218: u32,
    pub f21c: u32,
    pub f220: u32,
    /// : the dirty flags' dword (flags 32 and up land in the dwords after it: `dirty_words`).
    pub dirty: u32,
    pub f228: u32,
    pub f22c: u32,
    pub f230: u32,
    pub f234: u32,
    pub fade_out: u32,
    pub f240: u32,
    pub f244: u32,
    pub f248: u32,
    pub f24c: u32,
    pub f250: u8,
    /// : PCLevelAtSpawn.
    pub f251: u8,
    pub f254: u32,
    pub f258: u32,
    pub f25c: u32,
    pub f260: u32,
    /// : the client object (CSWCObject*), 0 for none.
    pub client: u32,
    /// The fields the constructor never writes.
    pub left: Leftovers,
}

/// What the constructor and destructor ask of the game beyond the object.
pub trait Lifecycle<T> {
    /// CServerExoApp::GetObjectArray's table (the server's).
    fn objects(&mut self) -> &mut GameObjectArray<T>;
    /// The object as the table holds it (its pointer in the game).
    fn handle(&self) -> T;
    /// GetWorldTimer->GetWorldTime(&day, &time).
    fn world_time(&mut self) -> (u32, u32);
}

impl<S> SwsObject<S> {
    /// CSWSObject::CSWSObject(type, id, is player character) over a block that held
    /// `left`; Err when the object table has no bucket for the id.
    pub fn construct<T: Copy + PartialEq, L: Lifecycle<T> + ?Sized>(env: &mut L, kind: u8, id: u32, player: bool, left: Leftovers) -> Result<SwsObject<S>, OutOfTable> {
        let mut o = SwsObject {
            vtable: GAME_OBJECT_VTABLE,
            id,
            kind,
            name: Loc::default(),
            groups: Groups::default(),
            tag: Vec::new(),
            portrait: [0; 16],
            portrait_id: 0,
            owned: 0,
            f40: 0,
            f44: 0,
            f50: 0,
            f54: 0,
            f58: 0,
            f5c: 0,
            f60: 0,
            f64: 0,
            f68: left.words[4],
            f70: 0,
            f74: 0,
            f78: 0,
            f7c: 0,
            f84: left.words[7],
            f8c: 0,
            area: 0,
            position: [0; 3],
            orientation: [0; 3],
            fbc: 0,
            head_started: (0, 0),
            made_at: (0, 0),
            animation: 0,
            animation_speed: 0,
            current_hp: 0,
            max_hp: 0,
            bonus_hp: 0,
            commandable: 0,
            ff0: 0,
            ff4: 0,
            ff8: 0,
            plot: 0,
            actions: VecDeque::new(),
            script_vars: ExoArray::new(),
            f110: 0,
            sw_vars: ([0; 5], [0; 0x20]),
            effects: ExoArray::new(),
            looping_visuals: ExoArray::new(),
            effects_on: ExoArray::new(),
            only_visuals: 0,
            f170: 0,
            f178: 0,
            last_hostile: 0,
            f180: 0,
            f184: 0,
            f188: 0,
            last_damage: None,
            f190: 0,
            f192: 0,
            f194: 0,
            f198: 0,
            f19c: 0,
            f1a0: 0,
            s1a8: Vec::new(),
            patterns: ExoArray::new(),
            listening: 0,
            matched: ExoArray::new(),
            immunities: None,
            f1d4: [0; 3],
            f1e0: 0,
            f1e4: 0,
            f1e8: 0,
            f1f0: 0,
            f1f4: 0,
            f1f8: 0,
            f1f9: 0,
            f1fc: 0,
            f200: 0,
            f204: 0,
            f208: 0,
            running_node: 0,
            f210: 0,
            f214: 0,
            f218: 0,
            f21c: 0,
            f220: 0,
            dirty: left.dirty,
            f228: 0,
            f22c: 0,
            f230: 0,
            f234: 0,
            fade_out: 0,
            f240: 0,
            f244: 0,
            f248: 0,
            f24c: 0,
            f250: 0,
            f251: 0,
            f254: 0,
            f258: 0,
            f25c: 0,
            f260: 0,
            client: 0,
            left,
        };
        // (The fields above that the body below writes are the block's leftovers until then; only
        // `left`'s are never written. Each assignment below is one of the constructor's.)
        o.vtable = VTABLE;
        o.name = Loc::default();
        o.tag = Vec::new();
        o.portrait = [0; 16];
        o.position = [0; 3];
        o.orientation = [0; 3];
        o.actions = VecDeque::new();
        o.script_vars = ExoArray::new();
        o.f110 = 0;
        o.sw_vars = ([0; 5], [0; 0x20]);
        o.effects = ExoArray::new();
        o.looping_visuals = ExoArray::new();
        o.effects_on = ExoArray::new();
        o.s1a8 = Vec::new();
        o.patterns = ExoArray::new();
        o.matched = ExoArray::new();
        o.f1d4 = [0; 3];
        o.set_position(&mut NoArea, [0; 3], 1, 1, 0);
        o.set_orientation([ONE, 0, 0]);
        o.animation = 10000;
        o.head_started = (0, 0);
        o.fbc = ONE;
        o.f8c = 0;
        if id == INVALID {
            let handle = env.handle();
            let mut new_id = o.id;
            env.objects().add_internal_object(&mut new_id, Some(handle), player)?;
            o.id = new_id;
        } else {
            let handle = env.handle();
            env.objects().add_object_at_pos(o.id, Some(handle))?;
        }
        o.current_hp = 1;
        o.max_hp = 1;
        o.bonus_hp = 0;
        o.owned = 0;
        o.f54 = INVALID;
        o.area = INVALID;
        o.f50 = 0;
        o.f58 = 0x2711;
        o.f5c = 0;
        o.commandable = 1;
        o.listening = 0;
        o.tag = Vec::new();
        o.ff0 = 1;
        o.ff4 = 1;
        o.ff8 = 0;
        o.animation_speed = ONE;
        o.f78 = u32::MAX;
        o.f7c = 0xff;
        o.f1a0 = INVALID;
        o.f54 = INVALID;
        o.last_hostile = INVALID;
        o.f184 = INVALID;
        o.f180 = INVALID;
        o.f178 = INVALID;
        o.f188 = INVALID;
        o.f1f4 = 0;
        o.f1f9 = 0xff;
        o.f1f8 = 0xff;
        o.f1e4 = u32::MAX;
        o.f1e8 = 0;
        o.f1e0 = INVALID;
        o.f1d4 = [0; 3];
        o.f1f0 = 0;
        o.f200 = u32::MAX;
        o.f204 = 0;
        o.f1fc = INVALID;
        o.f208 = 0;
        o.f198 = INVALID;
        o.f19c = 0;
        o.f170 = u32::MAX;
        o.immunities = Some([0; 15]);
        o.last_damage = Some([-1; 15]);
        o.f190 = 0;
        o.f192 = 0;
        o.f194 = INVALID;
        o.plot = 0;
        o.groups = Groups::default();
        o.running_node = 0;
        o.f210 = 0;
        o.f214 = 0;
        o.only_visuals = 0;
        o.portrait_id = 0xffff;
        o.f218 = 0;
        o.f21c = 0;
        o.f220 = 0;
        o.dirty = 0;
        o.f228 = 0;
        o.f22c = 0;
        o.f230 = 0;
        o.f234 = 0;
        o.fade_out = 0;
        o.f74 = 0;
        o.f240 = 0;
        o.f40 = 0;
        o.f44 = 0;
        o.f70 = 0;
        o.f60 = 0;
        o.f64 = 0;
        o.f244 = 0;
        o.f248 = 1;
        o.f24c = 0;
        o.f250 = 3;
        o.f251 = 0;
        o.f254 = 0;
        o.f258 = 0;
        o.client = 0;
        o.f25c = 0;
        o.made_at = env.world_time();
        o.f260 = 0;
        Ok(o)
    }

    /// The constructor's scalar fields at their offsets and widths: (offset, width, value), in
    /// offset order; the containers by their headers (count, capacity, whether a block is held).
    pub fn scalars(&self) -> Vec<(u16, u8, u32)> {
        let mut v = vec![
            (0x00, 4, self.vtable),
            (0x04, 4, self.id),
            (0x08, 1, self.kind as u32),
            (0x10, 4, self.name.strref),
            (0x14, 2, self.groups.counter as u32),
            (0x16, 2, self.groups.current as u32),
            (0x30, 2, self.portrait_id as u32),
            (0x34, 4, self.owned),
            (0x40, 4, self.f40),
            (0x44, 4, self.f44),
            (0x50, 4, self.f50),
            (0x54, 4, self.f54),
            (0x58, 4, self.f58),
            (0x5c, 4, self.f5c),
            (0x60, 4, self.f60),
            (0x64, 4, self.f64),
            (0x70, 4, self.f70),
            (0x74, 4, self.f74),
            (0x78, 4, self.f78),
            (0x7c, 1, self.f7c as u32),
            (0x8c, 4, self.f8c),
            (0x90, 4, self.area),
            (0x94, 4, self.position[0]),
            (0x98, 4, self.position[1]),
            (0x9c, 4, self.position[2]),
            (0xa0, 4, self.orientation[0]),
            (0xa4, 4, self.orientation[1]),
            (0xa8, 4, self.orientation[2]),
            (0xbc, 4, self.fbc),
            (0xc0, 4, self.head_started.0),
            (0xc4, 4, self.head_started.1),
            (0xc8, 4, self.made_at.0),
            (0xcc, 4, self.made_at.1),
            (0xd8, 4, self.animation),
            (0xdc, 4, self.animation_speed),
            (0xe0, 4, self.current_hp),
            (0xe4, 4, self.max_hp),
            (0xe8, 4, self.bonus_hp),
            (0xec, 4, self.commandable),
            (0xf0, 4, self.ff0),
            (0xf4, 4, self.ff4),
            (0xf8, 4, self.ff8),
            (0xfc, 4, self.plot),
            (0x108, 4, self.script_vars.len() as u32),
            (0x10c, 4, self.script_vars.capacity),
            (0x110, 4, self.f110),
        ];
        for (i, w) in self.sw_vars.0.iter().enumerate() {
            v.push((0x114 + 4 * i as u16, 4, *w));
        }
        for (i, b) in self.sw_vars.1.iter().enumerate() {
            v.push((0x128 + i as u16, 1, *b as u32));
        }
        for (at, count, capacity) in [
            (0x148, self.effects.len(), self.effects.capacity),
            (0x154, self.looping_visuals.len(), self.looping_visuals.capacity),
            (0x160, self.effects_on.len(), self.effects_on.capacity),
            (0x1b0, self.patterns.len(), self.patterns.capacity),
            (0x1c4, self.matched.len(), self.matched.capacity),
        ] {
            v.push((at + 4, 4, count as u32));
            v.push((at + 8, 4, capacity));
        }
        v.extend([
            (0x16c, 4, self.only_visuals),
            (0x170, 4, self.f170),
            (0x178, 4, self.f178),
            (0x17c, 4, self.last_hostile),
            (0x180, 4, self.f180),
            (0x184, 4, self.f184),
            (0x188, 4, self.f188),
            (0x190, 2, self.f190 as u32),
            (0x192, 1, self.f192 as u32),
            (0x194, 4, self.f194),
            (0x198, 4, self.f198),
            (0x19c, 4, self.f19c),
            (0x1a0, 4, self.f1a0),
            (0x1c0, 4, self.listening),
            (0x1d4, 4, self.f1d4[0]),
            (0x1d8, 4, self.f1d4[1]),
            (0x1dc, 4, self.f1d4[2]),
            (0x1e0, 4, self.f1e0),
            (0x1e4, 4, self.f1e4),
            (0x1e8, 1, self.f1e8 as u32),
            (0x1f0, 4, self.f1f0),
            (0x1f4, 4, self.f1f4),
            (0x1f8, 1, self.f1f8 as u32),
            (0x1f9, 1, self.f1f9 as u32),
            (0x1fc, 4, self.f1fc),
            (0x200, 4, self.f200),
            (0x204, 4, self.f204),
            (0x208, 4, self.f208),
            (0x20c, 4, self.running_node),
            (0x210, 2, self.f210 as u32),
            (0x214, 4, self.f214),
            (0x218, 4, self.f218),
            (0x21c, 4, self.f21c),
            (0x220, 4, self.f220),
            (0x224, 4, self.dirty),
            (0x228, 4, self.f228),
            (0x22c, 4, self.f22c),
            (0x230, 4, self.f230),
            (0x234, 4, self.f234),
            (0x238, 4, self.fade_out),
            (0x240, 4, self.f240),
            (0x244, 4, self.f244),
            (0x248, 4, self.f248),
            (0x24c, 4, self.f24c),
            (0x250, 1, self.f250 as u32),
            (0x251, 1, self.f251 as u32),
            (0x254, 4, self.f254),
            (0x258, 4, self.f258),
            (0x25c, 4, self.f25c),
            (0x260, 4, self.f260),
            (0x264, 4, self.client),
        ]);
        // and are fields of their own; the
        // constructor leaves them with the rest.
        v.push((0x68, 4, self.f68));
        v.push((0x84, 4, self.f84));
        for (at, w) in LEFT_UNWRITTEN.iter().zip(self.left.words) {
            if *at != 0x68 && *at != 0x84 {
                v.push((*at, 4, w));
            }
        }
        v.sort_by_key(|f| f.0);
        v
    }
}

/// What the destructor does beyond freeing the object's own blocks, in its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Teardown<S> {
    /// The object's deleting destructor.
    DeleteOwned(u32),
    /// ~CSWSExpression and the block freed, for each listen pattern (`patterns`' handles), in order.
    DestroyPattern(u32),
    /// CSWSObject::ClearMatchedExpressionStrings.
    ClearMatchedExpressionStrings,
    /// GetObjectArray->Delete(id).
    DeleteFromTable(u32),
    /// ~CGameEffect and the block freed, from the last effect to the first.
    DestroyEffect(u32),
    /// The action queue's nodes destroyed from the head: each node's situations
    /// DeleteScriptSituation is called on (while the VM exists).
    DeleteSituation(S),
    /// CSWCObject::DetachFromServerObject (0x7f2630) on the client object.
    DetachClient(u32),
}

impl<S> SwsObject<S> {
    /// ~CSWSObject: what it does to the game, in its order (`vm`: the VM exists). The
    /// effect list is emptied (SetSize(0)), the two blocks freed, the queue emptied head first and the
    /// client object detached, then the member destructors run (the arrays freed, the strings and the
    /// variable table destroyed).
    pub fn destroy(&mut self, vm: bool) -> Vec<Teardown<S>> {
        let mut out = Vec::new();
        if self.owned != 0 {
            out.push(Teardown::DeleteOwned(self.owned));
            self.owned = 0;
        }
        for &p in &self.patterns.items {
            if p != 0 {
                out.push(Teardown::DestroyPattern(p));
            }
        }
        out.push(Teardown::ClearMatchedExpressionStrings);
        out.push(Teardown::DeleteFromTable(self.id));
        for &e in self.effects.items.iter().rev() {
            if e != 0 {
                out.push(Teardown::DestroyEffect(e));
            }
        }
        self.effects.set_size(0, 0);
        self.immunities = None;
        self.last_damage = None;
        while let Some(node) = self.actions.pop_front() {
            out.extend(destroy_node(node, vm).into_iter().map(Teardown::DeleteSituation));
        }
        if self.client != 0 {
            out.push(Teardown::DetachClient(self.client));
            self.client = 0;
        }
        self.matched.free();
        self.patterns.free();
        self.s1a8.clear();
        self.effects_on.free();
        self.looping_visuals.free();
        self.effects.free();
        self.tag.clear();
        self.vtable = GAME_OBJECT_VTABLE;
        out
    }
}

/// CSWSObject::GetArea: GetObjectArray->GetGameObject, then the object's
/// virtual AsSWSArea (`as_area`); None when the table holds no object for the id (or the
/// game would read past its buckets) or the virtual answers null.
pub fn get_area<T: Copy + PartialEq, A>(table: &GameObjectArray<T>, area: u32, as_area: impl FnOnce(T) -> Option<A>) -> Option<A> {
    match table.get_game_object(area) {
        Ok((_, Some(o))) => as_area(o),
        _ => None,
    }
}

/// A world with no area for GetArea (the constructor's SetPosition never asks).
pub struct NoArea;

/// What SetPosition asks of the game.
pub trait PositionWorld {
    /// CSWSObject::GetArea: whether the object's area is an area the table holds
    fn area(&mut self, area: u32) -> bool;
    /// The virtual AsSWSCreature is not null (the game then reads the creature's stats'
    /// and drops it).
    fn is_creature(&mut self) -> bool;
    /// on the area: the area's record of where its objects are.
    fn moved_in_area(&mut self);
}

impl PositionWorld for NoArea {
    fn area(&mut self, _: u32) -> bool {
        false
    }
    fn is_creature(&mut self) -> bool {
        false
    }
    fn moved_in_area(&mut self) {}
}

/// operator== on two vectors: each component equal as a float (NaN never is, -0.0 is
/// 0.0).
pub fn same_vector(a: [u32; 3], b: [u32; 3]) -> bool {
    a.map(f32::from_bits) == b.map(f32::from_bits)
}

impl<S> SwsObject<S> {
    pub fn set_dirty_flag(&mut self, flag: u32) {
        let bit = 1 << (flag & 0x1f);
        if let Some(w) = self.dirty_word(flag >> 5) {
            *w |= bit;
        }
    }

    pub fn is_dirty_flag_set(&mut self, flag: u32) -> bool {
        let bit = 1 << (flag & 0x1f);
        self.dirty_word(flag >> 5).is_some_and(|w| *w & bit != 0)
    }

    pub fn clear_dirty_flag(&mut self, flag: u32) {
        let bit = 1u32 << (flag & 0x1f);
        if let Some(w) = self.dirty_word(flag >> 5) {
            *w &= !bit;
        }
    }

    /// The dword the dirty flags index: and the fields after it.
    fn dirty_word(&mut self, index: u32) -> Option<&mut u32> {
        Some(match index {
            0 => &mut self.dirty,
            1 => &mut self.f228,
            2 => &mut self.f22c,
            3 => &mut self.f230,
            4 => &mut self.f234,
            5 => &mut self.fade_out,
            _ => return None,
        })
    }

    pub fn set_position<W: PositionWorld + ?Sized>(&mut self, w: &mut W, position: [u32; 3], update: u32, _unused: u32, quiet: u32) {
        if same_vector(self.position, position) {
            return;
        }
        if quiet == 0 {
            self.set_dirty_flag(1);
        }
        let area = w.area(self.area);
        self.position = position;
        if update == 0 {
            return;
        }
        w.is_creature();
        if area {
            w.moved_in_area();
        }
    }

    pub fn set_orientation(&mut self, orientation: [u32; 3]) {
        self.orientation = orientation;
        self.set_dirty_flag(2);
    }

    pub fn set_area(&mut self, area_id: Option<u32>) {
        self.area = area_id.unwrap_or(INVALID);
    }

    pub fn set_animation(&mut self, animation: u32) {
        self.set_dirty_flag(0);
        self.animation = animation;
    }

    pub fn current_hit_points(&self, flag: u32) -> u32 {
        if flag == 1 { self.current_hp & 0xffff } else { self.current_hp.wrapping_add(self.bonus_hp) }
    }

    pub fn max_hit_points(&self, _flag: u32) -> u16 {
        self.max_hp as u16
    }

    pub fn get_portrait_id(&self) -> u16 {
        self.portrait_id
    }

    pub fn get_portrait(&self) -> [u8; 16] {
        self.portrait
    }

    pub fn set_portrait(&mut self, resref: [u8; 16]) {
        self.portrait = resref.map(|b| b.to_ascii_lowercase());
    }

    pub fn attach_client(&mut self, client: u32) {
        self.client = client;
    }

    /// CSWSObject::DetachFromClientObject.
    pub fn detach_client(&mut self) {
        self.client = 0;
    }

    /// : = 0, then = the high-resolution timer (microseconds) / 1000, its
    /// low dword (__aulldiv).
    pub fn stamp_time(&mut self, high_resolution_us: u64) {
        self.f70 = 0;
        self.f68 = (high_resolution_us / 1000) as u32;
    }

    pub fn damage_immunity(&self, bit: u8) -> i8 {
        let v = self.immunities.and_then(|b| b.get(bit as usize).copied()).unwrap_or(0) as i32;
        v.clamp(-100, 100) as i8
    }

    pub fn set_damage_immunity(&mut self, flags: u16, value: i8) {
        let v = value.clamp(-100, 100);
        if let Some(bit) = (0..15).find(|b| (flags as u32 >> b) & 1 != 0)
            && let Some(block) = self.immunities.as_mut()
        {
            block[bit] = v;
        }
    }

    pub fn last_damage(&self, flag: u32) -> i32 {
        match (0..15).find(|&b| 1u32 << b == flag) {
            Some(b) => self.last_damage.map_or(0, |d| d[b]),
            None => 0,
        }
    }

    pub fn add_looping_visual(&mut self, visual: u16, target: u32, flag: u8) {
        self.looping_visuals.add(LoopingVisual { visual, target, flag });
    }

    pub fn remove_looping_visual(&mut self, visual: u16) {
        if let Some(i) = self.looping_visuals.items.iter().rposition(|v| v.visual == visual) {
            self.looping_visuals.del_index(i);
        }
    }

    pub fn set_fade<W: FadeWorld + ?Sized>(&mut self, w: &mut W, which: Fade, value: u32) {
        if w.player_record(self.id, which, value) {
            return;
        }
        match which {
            Fade::Out => self.fade_out = value,
            Fade::F230 => self.f230 = value,
            Fade::F234 => self.f234 = value,
        }
    }

    pub fn get_client_object<W: ClientWorld + ?Sized>(&mut self, w: &mut W) -> u32 {
        if self.client == 0
            && let Some(client) = w.client_of(self.id)
        {
            self.client = client;
            if client != 0 {
                w.attach(client);
            }
        }
        self.client
    }
}

/// Which fade time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fade {
    Out,
    F230,
    F234,
}

/// What the fade setters ask of the game.
pub trait FadeWorld {
    /// The player's client object's update record for `id`: true when there is one (its field then
    /// set to `value`).
    fn player_record(&mut self, id: u32, which: Fade, value: u32) -> bool;
}

/// What GetClientObject asks of the client.
pub trait ClientWorld {
    /// The client object for the server id (None: found nothing; Some(0) its virtual
    /// answered 0).
    fn client_of(&mut self, id: u32) -> Option<u32>;
    /// CSWCObject::AttachmentFromServerObject(server object) on it.
    fn attach(&mut self, client: u32);
}

// The two branches set the same, but the second calls the virtual a second time, as the game does.
#[allow(clippy::if_same_then_else)]
pub fn damage_immunity_by_flags(flags: u16, mut immunity: impl FnMut(u8) -> i8) -> i8 {
    let mut low: i16 = 0;
    for b in 0..15u8 {
        if (flags as i32 >> b) & 1 == 0 {
            continue;
        }
        if low == 0 {
            low = immunity(b) as i16;
        } else if (immunity(b) as i16) < low {
            low = immunity(b) as i16;
        }
    }
    (low as i32).clamp(-100, 100) as i8
}

/// CSWSObject::AnimationStationary(animation): 0 for the animations that move
/// the object, else 1.
pub fn animation_stationary(animation: u16) -> u32 {
    const MOVING: [u16; 12] = [0x2712, 0x2713, 0x2714, 0x275e, 0x275f, 0x2765, 0x2764, 0x2767, 0x2766, 0x276d, 0x276e, 0x2795];
    (!MOVING.contains(&animation)) as u32
}

/// (the word): 1 for 0x2712, 0x276d and 0x2795.
pub fn walk_animation(animation: u16) -> u32 {
    matches!(animation, 0x2712 | 0x276d | 0x2795) as u32
}

pub mod virtuals {
    pub fn dialog_resref() -> [u8; 16] {
        [0; 16]
    }
    pub fn lock_orientation_to_object() -> u32 {
        super::INVALID
    }
    pub fn gender() -> u8 {
        0
    }
}

/// What GetDead asks of the object (the virtuals, which the creature's class answers).
pub trait DeadWorld {
    /// AsSWSCreature is not null.
    fn is_creature(&mut self) -> bool;
    /// The creature's.
    fn creature_10e8(&mut self) -> u32;
    /// The creature's GetCurrentHitPoints(0), its word.
    fn creature_current_hit_points(&mut self) -> i16;
    /// The object's own GetCurrentHitPoints(0), its word.
    fn current_hit_points(&mut self) -> i16;
}

/// CSWSObject::GetDead:
/// a creature with is dead at -10 hit points or fewer, any other creature at 0 or fewer, any
/// other object when its own GetCurrentHitPoints(0)'s word is 0 or less.
pub fn get_dead<W: DeadWorld + ?Sized>(w: &mut W) -> bool {
    if w.is_creature() && w.creature_10e8() != 0 {
        return w.creature_current_hit_points() <= -10;
    }
    if w.is_creature() {
        return w.creature_current_hit_points() <= 0;
    }
    w.current_hit_points() <= 0
}

/// What GetDamageLevel asks of the object.
pub trait DamageLevelWorld {
    /// AsSWSCreature is not null.
    fn is_creature(&mut self) -> bool;
    /// GetMaxHitPoints(1) and GetCurrentHitPoints(0), their words: the creature's
    /// (the maximum asked first) or the object's own (the current first).
    fn max_hit_points(&mut self) -> i16;
    fn current_hit_points(&mut self) -> i16;
}

/// CSWSObject::GetDamageLevel: the current hit points over the maximum (both ints
/// through the x87, the quotient stored as a float) against 0.95 (the float's value as a double)
/// 0.75, 0.5, 0.25 and 0.0: 0 from 0.95 up, then 1, 2, 3; 4 above 0 (and for a NaN, which compares
/// below each); 5 at 0 or less.
pub fn damage_level<W: DamageLevelWorld + ?Sized>(w: &mut W) -> u8 {
    let ratio = if w.is_creature() {
        let max = w.max_hit_points() as f64;
        let current = w.current_hit_points() as f64;
        (current / max) as f32
    } else {
        let current = w.current_hit_points() as f64;
        let max = w.max_hit_points() as f64;
        (current / max) as f32
    };
    let r = ratio as f64;
    // fcomp, then `test ah, 1` (C0, below or unordered): the next test.
    let below = |c: f64| r.is_nan() || r < c;
    if !below(0.95f32 as f64) {
        return 0;
    }
    if !below(0.75) {
        return 1;
    }
    if !below(0.5) {
        return 2;
    }
    if !below(0.25) {
        return 3;
    }
    // `test ah, 0x41; jp`: C0 and C3 both or neither (above, or unordered) is 4.
    let (c0, c3) = (r.is_nan() || r < 0.0, r.is_nan() || r == 0.0);
    if c0 == c3 { 4 } else { 5 }
}

/// What SetLastHostileActor asks of the game.
pub trait HostileWorld {
    /// (the server's GetGameObject): the object's type byte (+8) and id (+4), or None.
    fn object(&mut self, id: u32) -> Option<(u8, u32)>;
    /// For an area of effect: its virtual (AsSWSAreaOfEffectObject)'s (the creator)
    /// then GetCreatureByGameObjectID of it: the creature, if any.
    fn area_of_effect_creator(&mut self, id: u32) -> Option<Hostile>;
    /// For a creature: its AsSWSCreature.
    fn creature(&mut self, id: u32) -> Option<Hostile>;
    /// The creature's virtual GetDead.
    fn dead(&mut self, creature: &Hostile) -> u32;
    /// The creature's GetCurrentHitPoints(0), its word.
    fn current_hit_points(&mut self, creature: &Hostile) -> i16;
    /// This object's AsSWSCreature is not null.
    fn self_is_creature(&mut self) -> bool;
    /// This object's GetArea is not null.
    fn self_has_area(&mut self) -> bool;
    fn self_stats_78(&mut self) -> u32;
}

/// A creature SetLastHostileActor looks at: its id (+4), (in the party) and its stats'.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hostile {
    pub id: u32,
    pub party_member: u32,
    pub stats_78: u32,
}

pub fn set_last_hostile_actor<S, W: HostileWorld + ?Sized>(o: &mut SwsObject<S>, w: &mut W, actor: u32, direct: u32) {
    if direct == 1 {
        o.last_hostile = actor;
        return;
    }
    if o.plot == 1 {
        o.last_hostile = INVALID;
        return;
    }
    let Some((kind, id)) = w.object(actor) else { return };
    let creature = if kind == kind::AREA_OF_EFFECT {
        w.area_of_effect_creator(actor)
    } else if kind == kind::CREATURE && id != o.id {
        w.creature(actor)
    } else {
        None
    };
    let Some(c) = creature else {
        o.last_hostile = INVALID;
        return;
    };
    let dying = w.dead(&c) == 1 || (c.party_member != 0 && w.current_hit_points(&c) <= 0);
    if dying {
        o.last_hostile = INVALID;
        return;
    }
    if w.self_is_creature() && w.self_has_area() && c.stats_78 == w.self_stats_78() {
        return;
    }
    o.last_hostile = c.id;
}

/// What the effect list helpers read of an effect (CGameEffect: +8 the type, the SubType
/// the creator).
pub trait EffectView {
    fn kind(&self, effect: u32) -> u16;
    fn subtype(&self, effect: u32) -> u16;
    fn creator(&self, effect: u32) -> u32;
    /// CSWSObject::RemoveEffect(effect) on the object: the effects package's (it takes the effect
    /// out ).
    fn remove(&mut self, effects: &mut ExoArray<u32>, effect: u32);
}

impl<S> SwsObject<S> {
    pub fn remove_effects_by<W: EffectView + ?Sized>(&mut self, w: &mut W, creator: u32) {
        let mut i = 0;
        while i < self.effects.len() {
            let e = self.effects.items[i];
            if w.creator(e) == creator {
                w.remove(&mut self.effects, e);
            }
            i += 1;
        }
    }

    pub fn remove_effects_but_own<W: EffectView + ?Sized>(&mut self, w: &mut W, keep_own: u32) {
        if self.effects.is_empty() {
            return;
        }
        let mut i = self.effects.len() as i64;
        loop {
            i -= 1;
            if i < 0 {
                break;
            }
            let e = self.effects.items[i as usize];
            if e != 0 && w.subtype(e) & 7 != 4 && w.subtype(e) & 7 != 3 && w.kind(e) != 9 && (keep_own == 0 || w.creator(e) != self.id) {
                w.remove(&mut self.effects, e);
                i = self.effects.len() as i64;
            }
        }
        self.commandable = 1;
    }
}

pub fn forget_effects_on<S>(o: &mut SwsObject<S>, target: u32, target_effects: Option<&[u32]>) {
    let Some(creators) = target_effects else { return };
    if o.effects_on.is_empty() {
        return;
    }
    if creators.contains(&o.id) {
        return;
    }
    if o.effects_on.count(&target) != 0 {
        o.effects_on.remove(&target);
    }
}

/// A feedback message ReportOverflow sends (a CSWCCMessageData).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverflowMessage {
    /// SendFeedbackMessage's message number (the code's word).
    pub code: u16,
    /// Integers 0, 1.
    pub ints: Vec<u32>,
    /// Objects 0 (OBJECT_INVALID) and 1 (this object).
    pub objects: [u32; 2],
    /// String 1 (the tag), and for 0xa3 string 2.
    pub strings: Vec<Vec<u8>>,
}

/// What ReportOverflow asks of the game.
pub trait OverflowWorld {
    /// CServerExoApp::GetDebugMode is 1.
    fn debug_mode(&mut self) -> bool;
    /// The players (GetPlayerList, with the message object) whose game object is a creature: their
    /// creatures; None without a message object or a player list.
    fn player_creatures(&mut self) -> Option<Vec<u32>>;
    fn ai_master(&mut self) -> (Vec<u8>, u32, [u32; 5]);
    /// CSWSCreature::SendFeedbackMessage(code, message) on the creature.
    fn send(&mut self, creature: u32, message: OverflowMessage);
}

pub fn report_overflow<S, W: OverflowWorld + ?Sized>(o: &SwsObject<S>, w: &mut W, code: u32, a: u32, b: u32) {
    if !w.debug_mode() {
        return;
    }
    let Some(creatures) = w.player_creatures() else { return };
    for c in creatures {
        let mut m = OverflowMessage { code: code as u16, ints: vec![a, b], objects: [INVALID, o.id], strings: vec![o.tag.clone()] };
        if code == 0xa3 {
            let (text, count, flags) = w.ai_master();
            m.strings.push(text);
            m.ints.push(count);
            m.ints.push(flags[0].wrapping_add(flags[1].wrapping_mul(2)).wrapping_add(flags[2].wrapping_mul(4)).wrapping_add(flags[3].wrapping_mul(8)).wrapping_add(flags[4].wrapping_mul(0x10)));
        }
        w.send(c, m);
    }
}

/// What SetPortraitId asks of the game.
pub trait PortraitWorld {
    /// C2DA::GetCExoStringEntry(row, "BaseResRef", &out) on portraits.2da: the text ("" when the
    /// table has none).
    fn base_resref(&mut self, row: u16) -> Vec<u8>;
    /// The object's virtual SetPortrait.
    fn set_portrait(&mut self, resref: [u8; 16]);
}

pub fn set_portrait_id<S, W: PortraitWorld + ?Sized>(o: &mut SwsObject<S>, w: &mut W, id: u16) {
    let resref = if id < 0xfffe {
        let text = [&b"po_"[..], &w.base_resref(id)].concat();
        tsl_world::object::resref_of_text(&text)
    } else {
        [0; 16]
    };
    w.set_portrait(resref);
    o.portrait_id = id;
}

#[cfg(test)]
mod tests;
