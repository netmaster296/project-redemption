//! In the game's order, with `server` the target's server object (CSWCObject::GetServerObject):

/// An entry of the target menu's list 0 as the function reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: Vec<u8>,
    pub id: u32,
    pub stack: i32,
}

/// The target and the menu as the function reads them.
#[derive(Clone, Debug)]
pub struct In<'a> {
    /// GetServerObject: false for none (the name stays empty and the bar is left alone).
    pub server: bool,
    pub popup_name: &'a [u8],
    pub popup: u32,
    pub message_timer: f32,
    pub message: u32,
    pub lit: bool,
    /// The slot's list and the id remembered for it (-1: none).
    pub list: &'a [Entry],
    pub remembered: i32,
    /// CSWCObject's GetName.
    pub name: &'a [u8],
    /// The target's placeable, when dispatch table answers and its server placeable exists: whether it has an inventory
    /// what it holds and what UseSearch says are the game's to answer ([`Game`]).
    pub placeable: Option<bool>,
    /// What dispatch table (1) and (0) of the server object answer: the maximum and the current hit points.
    pub max: i32,
    pub current: i32,
}

/// What it does: the name SetNameLabel is given, the alpha stored and the two progress bar calls.
#[derive(Clone, Debug, PartialEq)]
pub struct Out {
    pub name: Vec<u8>,
    pub alpha: f32,
    /// SetMaxValue and SetCurValue's arguments, in that order; none without a server object.
    pub bar: Option<(i32, i32)>,
}

/// What the function asks the game: GetGUIString, the number of items the target placeable
/// holds and its placeables.2da UseSearch (C2DA::GetINTEntry on the appearance's row: 0 when the
/// row or column is not there).
pub trait Game {
    fn gui(&self, strref: u32) -> Vec<u8>;
    fn items(&self) -> u32;
    fn use_search(&self) -> i32;
}

/// for a target (None: the target pointer is null, so nothing but the empty name and the alpha).
pub fn target_name(game: &dyn Game, input: Option<&In>) -> Out {
    let mut out = Out { name: Vec::new(), alpha: 1.0, bar: None };
    let Some(i) = input else { return out };
    if !i.server {
        return out;
    }
    out.name = i.popup_name.to_vec();
    if i.popup == 0 {
        if i.message_timer > 0.0 {
            out.name = game.gui(i.message);
        } else {
            let entry = i.lit.then(|| entry_of(i.list, i.remembered)).flatten();
            match entry {
                Some(e) => {
                    out.name = e.name.clone();
                    if e.stack > 1 {
                        out.name.extend_from_slice(format!(" ({})", e.stack).as_bytes());
                    }
                }
                None => {
                    out.name = i.name.to_vec();
                    if i.placeable == Some(true) && game.items() == 0 {
                        let search = game.use_search();
                        out.name.extend_from_slice(b" (");
                        out.name.extend(game.gui(if search != 0 { 0x1ea6f } else { 0x1ea6e }));
                        out.name.push(b')');
                    }
                }
            }
        }
    }
    out.bar = Some((i.max as i16 as i32, i.current as i16 as i32));
    out
}

/// The entry the menu shows for slot 0: the remembered id's (the last match), else the first; none for an empty list.
fn entry_of(list: &[Entry], remembered: i32) -> Option<&Entry> {
    if list.is_empty() {
        return None;
    }
    let found = (remembered != -1).then(|| list.iter().rev().find(|e| e.id as i32 == remembered)).flatten();
    Some(found.unwrap_or(&list[0]))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Gui {
        items: u32,
        search: i32,
    }

    const GUI: Gui = Gui { items: 0, search: 0 };

    impl Game for Gui {
        fn gui(&self, strref: u32) -> Vec<u8> {
            format!("g{strref:x}").into_bytes()
        }
        fn items(&self) -> u32 {
            self.items
        }
        fn use_search(&self) -> i32 {
            self.search
        }
    }

    fn base<'a>() -> In<'a> {
        In { server: true, popup_name: b"popup", popup: 0, message_timer: 0.0, message: 0, lit: false, list: &[], remembered: -1, name: b"Technician", placeable: None, max: 40, current: 19 }
    }

    #[test]
    fn a_null_target_or_a_missing_server_object_gives_the_empty_name() {
        let out = target_name(&GUI, None);
        assert_eq!(out, Out { name: Vec::new(), alpha: 1.0, bar: None });
        let i = In { server: false, ..base() };
        assert_eq!(target_name(&GUI, Some(&i)), out);
    }

    #[test]
    fn the_bar_takes_the_hit_points_as_shorts_and_a_zero_maximum_stays_zero() {
        let i = In { max: 0, current: 19, ..base() };
        assert_eq!(target_name(&GUI, Some(&i)).bar, Some((0, 19)));
        let i = In { max: 0x1_0028, current: -1, ..base() };
        assert_eq!(target_name(&GUI, Some(&i)).bar, Some((0x28, -1)));
        let i = In { max: 40000, current: 70000, ..base() };
        assert_eq!(target_name(&GUI, Some(&i)).bar, Some((40000 - 65536, 70000 - 65536)));
    }

    #[test]
    fn the_name_is_the_popup_the_message_a_lit_entry_or_the_objects_own() {
        assert_eq!(target_name(&GUI, Some(&base())).name, b"Technician");
        // A popup number keeps the popup's name, whatever else is going on.
        let i = In { popup: 3, message_timer: 2.0, ..base() };
        assert_eq!(target_name(&GUI, Some(&i)).name, b"popup");
        // The message while its timer runs (a NaN timer or 0 is none).
        let i = In { message_timer: 2.0, message: 0x96d5, ..base() };
        assert_eq!(target_name(&GUI, Some(&i)).name, b"g96d5");
        let i = In { message_timer: f32::NAN, ..base() };
        assert_eq!(target_name(&GUI, Some(&i)).name, b"Technician");
        // The remembered entry of a lit slot, the stack after it above 1; the first without a match.
        let list = [Entry { name: b"Attack".to_vec(), id: 7, stack: 1 }, Entry { name: b"Grenade".to_vec(), id: 9, stack: 3 }];
        let i = In { lit: true, list: &list, remembered: 9, ..base() };
        assert_eq!(target_name(&GUI, Some(&i)).name, b"Grenade (3)");
        let i = In { lit: true, list: &list, remembered: 5, ..base() };
        assert_eq!(target_name(&GUI, Some(&i)).name, b"Attack");
        // Not lit, or an empty list: the object's name.
        let i = In { lit: false, list: &list, remembered: 9, ..base() };
        assert_eq!(target_name(&GUI, Some(&i)).name, b"Technician");
        let i = In { lit: true, list: &[], ..base() };
        assert_eq!(target_name(&GUI, Some(&i)).name, b"Technician");
    }

    #[test]
    fn an_empty_placeable_adds_whether_it_can_be_searched() {
        let i = In { placeable: Some(true), ..base() };
        assert_eq!(target_name(&Gui { items: 0, search: 0 }, Some(&i)).name, b"Technician (g1ea6e)");
        assert_eq!(target_name(&Gui { items: 0, search: 1 }, Some(&i)).name, b"Technician (g1ea6f)");
        // Items in it, or no inventory: the name alone.
        assert_eq!(target_name(&Gui { items: 2, search: 1 }, Some(&i)).name, b"Technician");
        let i = In { placeable: Some(false), ..base() };
        assert_eq!(target_name(&Gui { items: 0, search: 1 }, Some(&i)).name, b"Technician");
    }

    #[test]
    fn the_alpha_is_always_one() {
        let i = In { message_timer: 1.0, ..base() };
        assert_eq!(target_name(&GUI, Some(&i)).alpha, 1.0);
        let i = In { popup: 100, ..base() };
        assert_eq!(target_name(&GUI, Some(&i)).alpha, 1.0);
    }
}
