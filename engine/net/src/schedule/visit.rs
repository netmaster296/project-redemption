use crate::ids::ServerId;

pub trait VisitWorld {
    /// An object handle (the CSWSObject's address in the runtime).
    type Object: Copy;
    /// A LUO handle.
    type Luo: Copy;
    /// CGameObjectArray::GetGameObject(id) and the object's AsSWSObject; None when the array
    /// answers non-zero or the object is null.
    fn object(&mut self, id: ServerId) -> Option<Self::Object>;
    /// (0 or 1).
    fn visible(&mut self, object: Self::Object) -> u32;
    /// The object's + 0x260.
    fn always_visible(&mut self, object: Self::Object) -> bool;
    /// Writes the object's + 0x220.
    fn set_visible(&mut self, object: Self::Object, visible: u32);
    /// The object's id (+ 4).
    fn id(&mut self, object: Self::Object) -> u32;
    /// The player's game object's id (`CSWSPlayer::GetGameObject` + 4).
    fn own_id(&mut self) -> u32;
    /// GetLastUpdateObject's walk from the list's head for `+ 0x2c == id`.
    fn find_luo(&mut self, id: u32) -> Option<Self::Luo>;
    /// : the 'A' record and a new LUO.
    fn create(&mut self, object: Self::Object) -> (Self::Luo, u32, u32);
    /// The LUO's + 0x24 = 1.
    fn mark_visited(&mut self, luo: Self::Luo);
    fn compare(&mut self, object: Self::Object, luo: Self::Luo, own: bool) -> u32;
    fn equipment_compare(&mut self, object: Self::Object, luo: Self::Luo) -> u32;
    /// : the 'U' record.
    fn write_update(&mut self, object: Self::Object, luo: Self::Luo, mask: u32, equipment: u32);
    fn store(&mut self, object: Self::Object, luo: Self::Luo, mask: u32);
    fn equipment_store(&mut self, object: Self::Object, luo: Self::Luo, equipment: u32);
    /// : the single 'D' record.
    fn write_delete(&mut self, id: u32);
}

/// What one visit did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Visit {
    /// The object was found.
    pub found: bool,
    /// The value written to + 0x220.
    pub visible: u32,
    /// A LUO was made.
    pub created: bool,
    pub mask: u32,
    pub equipment: u32,
}

/// : the LUO, the mask and the equipment mask, and whether it was made.
pub fn find_or_create<W: VisitWorld>(w: &mut W, object: W::Object) -> (W::Luo, u32, u32, bool) {
    let own = w.own_id();
    let id = w.id(object);
    match w.find_luo(id) {
        None => {
            let (luo, mask, equipment) = w.create(object);
            (luo, mask, equipment, true)
        }
        Some(luo) => {
            w.mark_visited(luo);
            let mask = w.compare(object, luo, id == own);
            let equipment = w.equipment_compare(object, luo);
            (luo, mask, equipment, false)
        }
    }
}

pub fn visit<W: VisitWorld>(w: &mut W, id: ServerId) -> Visit {
    let Some(object) = w.object(id) else { return Visit::default() };
    let mut visible = w.visible(object);
    if w.always_visible(object) {
        visible = 1;
    }
    w.set_visible(object, visible);
    if visible != 1 {
        let id = w.id(object);
        w.write_delete(id);
        return Visit { found: true, visible, ..Default::default() };
    }
    let (luo, mask, equipment, created) = find_or_create(w, object);
    if mask != 0 || equipment != 0 {
        w.write_update(object, luo, mask, equipment);
    }
    w.store(object, luo, mask);
    w.equipment_store(object, luo, equipment);
    Visit { found: true, visible, created, mask, equipment }
}

pub const FRAME_OBJECT: u32 = 0x7f00_0000;

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Log {
        steps: Vec<String>,
        visible: u32,
        always: bool,
        luo: Option<u32>,
        own: u32,
        masks: (u32, u32),
    }

    impl VisitWorld for Log {
        type Object = u32;
        type Luo = u32;
        fn object(&mut self, id: ServerId) -> Option<u32> {
            (id.0 != 0).then_some(id.0)
        }
        fn visible(&mut self, _: u32) -> u32 {
            self.visible
        }
        fn always_visible(&mut self, _: u32) -> bool {
            self.always
        }
        fn set_visible(&mut self, _: u32, v: u32) {
            self.steps.push(format!("220={v}"));
        }
        fn id(&mut self, o: u32) -> u32 {
            o
        }
        fn own_id(&mut self) -> u32 {
            self.own
        }
        fn find_luo(&mut self, _: u32) -> Option<u32> {
            self.luo
        }
        fn create(&mut self, _: u32) -> (u32, u32, u32) {
            self.steps.push("create".into());
            (9, 0, 0)
        }
        fn mark_visited(&mut self, l: u32) {
            self.steps.push(format!("visited {l}"));
        }
        fn compare(&mut self, _: u32, _: u32, own: bool) -> u32 {
            self.steps.push(format!("compare own={own}"));
            self.masks.0
        }
        fn equipment_compare(&mut self, _: u32, _: u32) -> u32 {
            self.steps.push("equipment".into());
            self.masks.1
        }
        fn write_update(&mut self, _: u32, _: u32, m: u32, e: u32) {
            self.steps.push(format!("U {m:#x} {e:#x}"));
        }
        fn store(&mut self, _: u32, _: u32, m: u32) {
            self.steps.push(format!("store {m:#x}"));
        }
        fn equipment_store(&mut self, _: u32, _: u32, e: u32) {
            self.steps.push(format!("estore {e:#x}"));
        }
        fn write_delete(&mut self, id: u32) {
            self.steps.push(format!("D {id}"));
        }
    }

    #[test]
    fn a_visit_runs_the_glue_in_order() {
        let mut w = Log { visible: 1, luo: Some(4), own: 5, masks: (0x40, 0), ..Default::default() };
        visit(&mut w, ServerId(5));
        assert_eq!(w.steps, ["220=1", "visited 4", "compare own=true", "equipment", "U 0x40 0x0", "store 0x40", "estore 0x0"]);
        // Nothing changed: no record, the stores still run.
        let mut w = Log { visible: 1, luo: Some(4), own: 5, ..Default::default() };
        visit(&mut w, ServerId(6));
        assert_eq!(w.steps, ["220=1", "visited 4", "compare own=false", "equipment", "store 0x0", "estore 0x0"]);
        // Not visible, unless + 0x260.
        let mut w = Log { visible: 0, ..Default::default() };
        visit(&mut w, ServerId(6));
        assert_eq!(w.steps, ["220=0", "D 6"]);
        let mut w = Log { visible: 0, always: true, ..Default::default() };
        let v = visit(&mut w, ServerId(6));
        assert!(v.created);
        assert_eq!(w.steps, ["220=1", "create", "store 0x0", "estore 0x0"]);
        assert_eq!(visit(&mut Log::default(), ServerId(0)), Visit::default());
    }
}
