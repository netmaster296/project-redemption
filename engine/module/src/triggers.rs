//! Per element of struct id 1 (others skipped, as are elements GetListElement fails on):
//! ObjectId (default OBJECT_INVALID) into a new CSWSTrigger (allocator(0x358) and the
//! constructor, which takes the next id for OBJECT_INVALID); without templates
//! CSWSTrigger::LoadTrigger on the element, then X/Y/ZPosition; with templates the element's
//! TemplateResRef into CSWSTrigger::LoadFromTemplate (missing either: the trigger deleted), then
//! the GIT's LinkedToModule (a CResRef copied to the trigger's string), TransitionDestination
//! (the template's as the default), LinkedTo, LinkedToFlags, X/Y/ZPosition into
//! CSWSObject::SetPosition(p, 1, 1, 0) and the Geometry list (LoadTriggerGeometry when there). A
//! trigger whose load failed is deleted (its deleting destructor). A kept one: for a save
//! CSWSObject::LoadObjectState on the element, CSWSTrigger::AddToArea(area, x, y, z,!from_save)
//! and when it's a trap its id appended to the area's traps (
//! CExoArrayList::Add).

/// GetElementType's trigger.
pub const STRUCT_ID: u32 = 1;
/// A trigger's : it's a trap.
pub const IS_TRAP: usize = 0x2fc;
/// The area's traps (a CExoArrayList of ids).
pub const AREA_TRAPS: usize = 0x130;

/// GetList's elements: per index the element and its struct id (None where GetListElement fails).
pub type Elements<E> = Vec<Option<(E, u32)>>;

/// The GIT's list and the game's trigger functions, as LoadTriggers calls them.
pub trait TriggerList {
    /// A list element (a CResStruct).
    type Element: Copy;
    /// A trigger under construction.
    type Trigger;
    /// GetList(top, "TriggerList") (None: no list), then per index GetListElement (None where
    /// it fails) and GetElementType.
    fn elements(&mut self) -> Option<Elements<Self::Element>>;
    /// ReadFieldDWORD(e, "ObjectId", OBJECT_INVALID).
    fn object_id(&mut self, e: Self::Element) -> u32;
    /// operator new(0x358) and CSWSTrigger::CSWSTrigger(id) (None: new failed).
    fn new_trigger(&mut self, id: u32) -> Option<Self::Trigger>;
    /// CSWSTrigger::LoadTrigger(gff, e).
    fn load(&mut self, t: &mut Self::Trigger, e: Self::Element) -> bool;
    /// ReadFieldCResRef(e, "TemplateResRef", ""): the resref when the field is there.
    fn template(&mut self, e: Self::Element) -> Option<[u8; 16]>;
    /// CSWSTrigger::LoadFromTemplate(resref).
    fn load_from_template(&mut self, t: &mut Self::Trigger, resref: &[u8; 16]) -> bool;
    /// The GIT's LinkedToModule, TransitionDestination, LinkedTo and LinkedToFlags over the
    /// template's.
    fn git_fields(&mut self, t: &mut Self::Trigger, e: Self::Element);
    /// ReadFieldFLOAT(e, "XPosition" / "YPosition" / "ZPosition", 0.0): the bits.
    fn position(&mut self, e: Self::Element) -> [u32; 3];
    /// CSWSObject::SetPosition(p, 1, 1, 0).
    fn set_position(&mut self, t: &mut Self::Trigger, p: [u32; 3]);
    /// GetList(e, "Geometry") and, when there, CSWSTrigger::LoadTriggerGeometry(gff, list).
    fn geometry(&mut self, t: &mut Self::Trigger, e: Self::Element);
    /// The trigger's deleting destructor.
    fn delete(&mut self, t: Self::Trigger);
    /// CSWSObject::LoadObjectState(gff, e).
    fn load_object_state(&mut self, t: &mut Self::Trigger, e: Self::Element);
    /// CSWSTrigger::AddToArea(area, x, y, z, run_scripts).
    fn add_to_area(&mut self, t: &mut Self::Trigger, p: [u32; 3], run_scripts: bool);
    fn is_trap(&mut self, t: &Self::Trigger) -> bool;
    /// The area's traps: CExoArrayList::Add(the trigger's id).
    fn add_trap(&mut self, t: &Self::Trigger);
    /// The trigger is the area's now (the host keeps it).
    fn keep(&mut self, t: Self::Trigger);
}

/// CSWSArea::LoadTriggers(gff, top, from_save, use_templates).
pub fn load_triggers<H: TriggerList>(h: &mut H, from_save: bool, use_templates: bool) -> u32 {
    let Some(elements) = h.elements() else { return 1 };
    for (e, kind) in elements.into_iter().flatten() {
        if kind != STRUCT_ID {
            continue;
        }
        let id = h.object_id(e);
        let Some(mut t) = h.new_trigger(id) else { continue };
        let position = if !use_templates {
            if !h.load(&mut t, e) {
                h.delete(t);
                continue;
            }
            h.position(e)
        } else {
            let loaded = match h.template(e) {
                Some(resref) => h.load_from_template(&mut t, &resref),
                None => false,
            };
            if !loaded {
                h.delete(t);
                continue;
            }
            h.git_fields(&mut t, e);
            let p = h.position(e);
            h.set_position(&mut t, p);
            h.geometry(&mut t, e);
            p
        };
        if from_save {
            h.load_object_state(&mut t, e);
        }
        h.add_to_area(&mut t, position, !from_save);
        if h.is_trap(&t) {
            h.add_trap(&t);
        }
        h.keep(t);
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Elements as (struct id, object id, loads, template, trap); the calls recorded.
    struct List {
        elements: Vec<Option<(u32, u32, bool, Option<u8>, bool)>>,
        calls: Vec<String>,
        kept: Vec<u32>,
    }

    impl TriggerList for List {
        type Element = usize;
        type Trigger = (usize, u32);
        fn elements(&mut self) -> Option<Vec<Option<(usize, u32)>>> {
            Some(self.elements.iter().enumerate().map(|(i, e)| e.map(|e| (i, e.0))).collect())
        }
        fn object_id(&mut self, e: usize) -> u32 {
            self.elements[e].unwrap().1
        }
        fn new_trigger(&mut self, id: u32) -> Option<(usize, u32)> {
            self.calls.push(format!("new {id:#x}"));
            Some((usize::MAX, id))
        }
        fn load(&mut self, t: &mut (usize, u32), e: usize) -> bool {
            t.0 = e;
            self.calls.push(format!("load {e}"));
            self.elements[e].unwrap().2
        }
        fn template(&mut self, e: usize) -> Option<[u8; 16]> {
            self.elements[e].unwrap().3.map(|b| [b; 16])
        }
        fn load_from_template(&mut self, t: &mut (usize, u32), r: &[u8; 16]) -> bool {
            let e = self.elements.iter().position(|x| x.and_then(|x| x.3) == Some(r[0])).unwrap();
            t.0 = e;
            self.calls.push(format!("template {}", r[0]));
            self.elements[e].unwrap().2
        }
        fn git_fields(&mut self, _: &mut (usize, u32), e: usize) {
            self.calls.push(format!("git fields {e}"));
        }
        fn position(&mut self, e: usize) -> [u32; 3] {
            [e as u32; 3]
        }
        fn set_position(&mut self, _: &mut (usize, u32), p: [u32; 3]) {
            self.calls.push(format!("set position {}", p[0]));
        }
        fn geometry(&mut self, _: &mut (usize, u32), e: usize) {
            self.calls.push(format!("geometry {e}"));
        }
        fn delete(&mut self, t: (usize, u32)) {
            self.calls.push(format!("delete {:#x}", t.1));
        }
        fn load_object_state(&mut self, _: &mut (usize, u32), e: usize) {
            self.calls.push(format!("state {e}"));
        }
        fn add_to_area(&mut self, _: &mut (usize, u32), p: [u32; 3], scripts: bool) {
            self.calls.push(format!("add {} {scripts}", p[0]));
        }
        fn is_trap(&mut self, t: &(usize, u32)) -> bool {
            self.elements[t.0].unwrap().4
        }
        fn add_trap(&mut self, t: &(usize, u32)) {
            self.calls.push(format!("trap {:#x}", t.1));
        }
        fn keep(&mut self, t: (usize, u32)) {
            self.kept.push(t.1);
        }
    }

    #[test]
    fn a_saved_list_and_a_templated_one() {
        let mut l = List { elements: vec![Some((1, 0x10, true, None, false)), None, Some((4, 0x11, true, None, false)), Some((1, 0x12, false, None, false)), Some((1, 0x13, true, None, true))], calls: Vec::new(), kept: Vec::new() };
        assert_eq!(load_triggers(&mut l, true, false), 1);
        assert_eq!(l.kept, [0x10, 0x13]);
        assert_eq!(l.calls, ["new 0x10", "load 0", "state 0", "add 0 false", "new 0x12", "load 3", "delete 0x12", "new 0x13", "load 4", "state 4", "add 4 false", "trap 0x13"]);
        let invalid = crate::layout::INVALID;
        let mut l = List { elements: vec![Some((1, invalid, true, Some(7), false)), Some((1, invalid, true, None, false))], calls: Vec::new(), kept: Vec::new() };
        load_triggers(&mut l, false, true);
        assert_eq!(l.calls, ["new 0x7f000000", "template 7", "git fields 0", "set position 0", "geometry 0", "add 0 true", "new 0x7f000000", "delete 0x7f000000"]);
    }
}
