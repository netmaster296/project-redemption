//! `RecordingClient`: a `ClientWorld` that records its calls ( section 5
//! "Tests and oracles"). The decoder tests, the recorded-session replays and the client reference
//! compare what a frame makes a client do with it.
//!
//! It implements the 'U' group (`place`, `animate`, `effects`, `lockable`, `portrait`
//! `creature_fields`, `appearance`), the 'A', 'D' and 'W' records (`create_object`, `delete_object`
//! `end_of_update`) and the single messages 5/2 and 3/8 (`object_control`, `unload_module`), and says it supports every mask bit but those in
//! `decline` (so the provided `update_object` fans out, or leaves the record whole to a
//! test that wants to see the fallback). Every other method keeps its declining default.

use super::world::{Applied, BnxApply, ClientWorld, Deletion, FeedbackApply, ItemApply, ObjectApply, PlayerApply, SessionApply, SoundApply};
use crate::ids::ClientId;
use crate::update::{Appearance, CreateBody, CreatureAnimation, CreatureFields, Lockable, Path, Vfx};

/// One call a `ClientWorld` method received.
#[derive(Clone, Debug, PartialEq)]
pub enum ClientCall {
    Place { id: ClientId, position: Option<[u32; 3]>, orientation: Option<([u32; 3], Option<ClientId>)> },
    Animate { id: ClientId, animation: u16, speed: u32, creature: Option<CreatureAnimation>, path: Path },
    Effects { id: ClientId, delta: Vec<(u8, Vfx)> },
    Lockable { id: ClientId, lockable: Lockable },
    Portrait { id: ClientId, portrait: u16, resref: [u8; 16] },
    /// `mask` is the fields mask the fan-out passed (the field bits only).
    CreatureFields { id: ClientId, mask: u32, fields: CreatureFields },
    Appearance { id: ClientId, appearance: Appearance },
    /// An 'A' record.
    Create { id: ClientId, object_type: u8, body: CreateBody },
    /// A 'D' record.
    Delete(Deletion),
    /// The 'W' record.
    EndOfUpdate { stage: u8, stages: u8 },
    /// 3/8.
    UnloadModule,
    /// 5/2.
    ObjectControl(ClientId),
    Reply(Vec<u8>),
}

/// A client that only records.
#[derive(Clone, Debug, Default)]
pub struct RecordingClient {
    pub calls: Vec<ClientCall>,
    /// Mask bits `supports` refuses (0: it supports all).
    pub decline: u32,
}

impl RecordingClient {
    pub fn new() -> Self {
        Self::default()
    }

    /// A client that leaves records with any of `bits` to the game.
    pub fn declining(bits: u32) -> Self {
        RecordingClient { calls: Vec::new(), decline: bits }
    }

    /// The calls made so far, taken out.
    pub fn take(&mut self) -> Vec<ClientCall> {
        std::mem::take(&mut self.calls)
    }
}

impl SessionApply for RecordingClient {
    fn unload_module(&mut self) -> Applied {
        self.calls.push(ClientCall::UnloadModule);
        Ok(())
    }
}

impl PlayerApply for RecordingClient {
    fn object_control(&mut self, id: ClientId) -> Applied {
        self.calls.push(ClientCall::ObjectControl(id));
        Ok(())
    }
}

impl ItemApply for RecordingClient {}
impl FeedbackApply for RecordingClient {}
impl SoundApply for RecordingClient {}
impl BnxApply for RecordingClient {}

impl ObjectApply for RecordingClient {
    fn create_object(&mut self, id: ClientId, object_type: u8, body: &CreateBody) -> Applied {
        self.calls.push(ClientCall::Create { id, object_type, body: body.clone() });
        Ok(())
    }

    fn delete_object(&mut self, d: &Deletion) -> Applied {
        self.calls.push(ClientCall::Delete(d.clone()));
        Ok(())
    }

    fn end_of_update(&mut self, stage: u8, stages: u8) -> Applied {
        self.calls.push(ClientCall::EndOfUpdate { stage, stages });
        Ok(())
    }

    fn supports(&self, mask: u32) -> bool {
        mask & self.decline == 0
    }

    fn place(&mut self, id: ClientId, position: Option<[u32; 3]>, orientation: Option<([u32; 3], Option<ClientId>)>) -> Applied {
        self.calls.push(ClientCall::Place { id, position, orientation });
        Ok(())
    }

    fn animate(&mut self, id: ClientId, animation: u16, speed: u32, creature: Option<&CreatureAnimation>, path: &Path) -> Applied {
        self.calls.push(ClientCall::Animate { id, animation, speed, creature: creature.cloned(), path: path.clone() });
        Ok(())
    }

    fn effects(&mut self, id: ClientId, delta: &[(u8, Vfx)]) -> Applied {
        self.calls.push(ClientCall::Effects { id, delta: delta.to_vec() });
        Ok(())
    }

    fn lockable(&mut self, id: ClientId, l: &Lockable) -> Applied {
        self.calls.push(ClientCall::Lockable { id, lockable: *l });
        Ok(())
    }

    fn portrait(&mut self, id: ClientId, portrait: u16, resref: &[u8; 16]) -> Applied {
        self.calls.push(ClientCall::Portrait { id, portrait, resref: *resref });
        Ok(())
    }

    fn creature_fields(&mut self, id: ClientId, mask: u32, f: &CreatureFields) -> Applied {
        self.calls.push(ClientCall::CreatureFields { id, mask, fields: f.clone() });
        Ok(())
    }

    fn appearance(&mut self, id: ClientId, a: &Appearance) -> Applied {
        self.calls.push(ClientCall::Appearance { id, appearance: a.clone() });
        Ok(())
    }
}

impl ClientWorld for RecordingClient {
    fn reply(&mut self, frame: Vec<u8>) {
        self.calls.push(ClientCall::Reply(frame));
    }
}
