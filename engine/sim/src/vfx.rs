//! The visual effects the server sends its clients, as requests the viewer drains (the movie
//! routines' pattern: movies.rs). "Visual effects".

use std::collections::HashMap;

/// OBJECT_INVALID.
const INVALID: u32 = 0x7f00_0000;

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// 5/3: a visual played once on the object (OBJECT_INVALID: at `point`, the client's dummy
    /// creature). `other` and `flag` are a beam's (the effect's object 0 and integer 1).
    Once { visual: u16, on: u32, point: [f32; 3], other: u32, flag: u8 },
    /// The looping list's 'A': a kept visual on the object, its target (a beam's other end:
    /// the effect's object 0) and its flag byte (integer 1).
    Add { visual: u16, on: u32, target: u32, flag: u8 },
    /// 'D': the kept visual taken off (DeleteVisualEffect: the client's cessation).
    Delete { visual: u16, on: u32 },
    /// : the spell's cast visual (and projectile) on the caster.
    Cast { caster: u32, spell: u32, target: u32, point: [f32; 3], travel_ms: Option<u32> },
}

/// The requests not yet taken, and the looping lists as last sent.
#[derive(Clone, Debug, Default)]
pub struct Visuals {
    pub requests: Vec<Request>,
    sent: HashMap<u32, Vec<(u16, u32, u8)>>,
}

impl Visuals {
    /// The requests since the last take, oldest first.
    pub fn take(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    /// A one-shot visual the server sent (RulesView's `client_visuals`): on its object, or at
    /// its point when the object is OBJECT_INVALID.
    pub fn sent_once(&mut self, on: u32, visual: &tsl_rules::effect_extra::ClientVisual) {
        // A scattered miss goes to its point (the client's dummy creature there).
        let on = if visual.from == INVALID { INVALID } else { on };
        self.requests.push(Request::Once { visual: visual.visual, on, point: visual.point, other: visual.target, flag: visual.flag });
    }

    /// PlayVisualEffect on an area: a one-shot visual at a point.
    pub fn at_point(&mut self, visual: i32, position: [u32; 3]) {
        self.requests.push(Request::Once { visual: visual as u16, on: INVALID, point: position.map(f32::from_bits), other: INVALID, flag: 0 });
    }

    /// The 'U' record's looping-visual delta for one object: `current` its list now; what it
    /// adds and deletes become requests, and the list is kept as sent.
    pub fn sync(&mut self, on: u32, current: &[(u16, u32, u8)]) {
        let last = self.sent.get(&on).map(Vec::as_slice).unwrap_or_default();
        if last == current {
            return;
        }
        let entry = |(k, &(id, object, byte8)): (usize, &(u16, u32, u8))| tsl_net::update::Vfx { key: k as u32, id, object: tsl_net::ids::ServerId(object).client(), byte8, beam: tsl_rules::effect_extra::is_beam(id) };
        let now: Vec<tsl_net::update::Vfx> = current.iter().enumerate().map(entry).collect();
        let before: Vec<tsl_net::update::Vfx> = last.iter().enumerate().map(entry).collect();
        for (kind, v) in tsl_net::update::effect_delta(&now, &before) {
            self.requests.push(match kind {
                b'A' => Request::Add { visual: v.id, on, target: v.object.server().raw(), flag: v.byte8 },
                _ => Request::Delete { visual: v.id, on },
            });
        }
        if current.is_empty() {
            self.sent.remove(&on);
        } else {
            self.sent.insert(on, current.to_vec());
        }
    }

    /// One entry of a 'U' record's 0x8 delta ( against the player's LUO, which keeps
    /// what was sent): 'A' adds the kept visual, 'D' takes it off.
    pub fn sent_by_update(&mut self, on: u32, kind: u8, visual: u16, target: u32, flag: u8) {
        self.requests.push(if kind == b'A' { Request::Add { visual, on, target, flag } } else { Request::Delete { visual, on } });
    }

    /// An object gone from the area: delete every previously-sent looping visual on it so
    /// cross-object beams (e.g. lightning attached to the caster's hand) never linger after
    /// the target disappears.
    pub fn forget(&mut self, on: u32) {
        if let Some(prev) = self.sent.remove(&on) {
            for (visual, _, _) in prev {
                self.requests.push(Request::Delete { visual, on });
            }
        }
    }
}

/// After a frame: every creature's looping list against what was last sent. With client updates
/// on, nothing: the 'U' records send the delta (`Visuals::sent_by_update`).
pub fn sync_area(runner: &mut crate::script::Runner) {
    if runner.server.client.is_some() {
        return;
    }
    let Some(area) = runner.server.area.as_ref() else { return };
    type List = Vec<(u16, u32, u8)>;
    let lists: Vec<(u32, List)> = area
        .objects
        .values()
        .filter_map(|t| match t {
            crate::Thing::Creature(c) => Some((c.data.object.id.0, c.data.effect_fields.looping_visuals.clone())),
            crate::Thing::Door(d) => {
                let id = d.object.id.0;
                Some((id, runner.server.state(id).map_or_else(Vec::new, |s| s.looping_visuals.clone())))
            }
            crate::Thing::Placeable(p) => {
                let id = p.object.id.0;
                Some((id, runner.server.state(id).map_or_else(Vec::new, |s| s.looping_visuals.clone())))
            }
            _ => None,
        })
        .collect();
    let vfx = &mut runner.server.vfx;
    let known: Vec<u32> = vfx.sent.keys().copied().filter(|id| !lists.iter().any(|(o, _)| o == id)).collect();
    for id in known {
        vfx.forget(id);
    }
    for (id, list) in lists {
        vfx.sync(id, &list);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_delta_adds_then_deletes() {
        let mut v = Visuals::default();
        v.sync(7, &[(2040, INVALID, 0)]);
        assert_eq!(v.take(), [Request::Add { visual: 2040, on: 7, target: INVALID, flag: 0 }]);
        v.sync(7, &[(2040, INVALID, 0)]);
        assert!(v.take().is_empty(), "nothing new");
        // A beam (2038) from object 9 to 7 added, the shield removed: 'A' first, then 'D'.
        v.sync(7, &[(2038, 9, 0)]);
        assert_eq!(v.take(), [Request::Add { visual: 2038, on: 7, target: 9, flag: 0 }, Request::Delete { visual: 2040, on: 7 }]);
        // The same beam id from another object is another beam; a second non-beam of an id
        // already added is not sent again.
        v.sync(7, &[(2038, 9, 0), (2038, 11, 0), (2002, INVALID, 0), (2002, INVALID, 0)]);
        assert_eq!(v.take(), [Request::Add { visual: 2038, on: 7, target: 11, flag: 0 }, Request::Add { visual: 2002, on: 7, target: INVALID, flag: 0 }]);
        v.sync(7, &[]);
        assert_eq!(v.take().len(), 4, "every entry the object no longer has is deleted");
        // Forgetting a removed object emits Request::Delete for its active beams.
        v.sync(8, &[(2038, 9, 0)]);
        let _ = v.take();
        v.forget(8);
        assert_eq!(v.take(), [Request::Delete { visual: 2038, on: 8 }]);
    }
}
