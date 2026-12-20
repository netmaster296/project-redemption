use tsl_world::Encounter;

use crate::{Declined, Runtime};

/// What the destructor frees, in the
/// order of the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freed {
    Creatures,
    /// : the inside list's ids (the constructor always allocates it).
    InsideList,
    /// : the shape's points.
    Points,
    /// : the shape's indices.
    Indices,
    /// : the spawn points.
    SpawnPoints,
    /// : the spawn list's entry at this index (taken out of the list, then deleted).
    SpawnEntry(usize),
    /// : the fractional CR vector (its buffer, then the vector).
    FractionalCr,
}

/// Every call the three functions make outside the encounter. The implementor knows the
/// encounter they are for.
pub trait Life {
    /// CSWSObject::GetArea: the area the encounter is in.
    fn area(&mut self) -> Option<u32>;
    /// CSWSArea::RemoveObjectFromArea(encounter id) on the area.
    fn area_removes(&mut self, area: u32);
    fn subareas_remove(&mut self, area: u32);
    /// CSWSObject::SetArea.
    fn set_area(&mut self, area: Option<u32>);
    /// CSWSObject::SetPosition(position, a, b, c): the arguments as pushed, the
    /// first after the position being.
    fn set_position(&mut self, at: [f32; 3], a: u32, b: u32, c: u32);
    /// CSWSArea::AddObjectToArea(encounter id, flag) on the area.
    fn area_adds(&mut self, area: u32, flag: u32);
    fn subareas_append(&mut self, area: u32);
    /// CServerAIMaster::RemoveObject.
    fn ai_remove(&mut self);
    /// CServerExoApp::GetModule: whether there is a module.
    fn module(&mut self) -> bool;
    fn lookup_remove(&mut self);
    /// A block or list given back.
    fn free(&mut self, what: Freed);
}

/// CSWSEncounter::RemoveFromArea: out of the area's object list and
/// its subarea list if it is in an area; then no area and the position (0, 0, 0) (`SetPosition(v, 1, 1, 0)`).
pub fn remove_from_area<L: Life + ?Sized>(env: &mut L) {
    if env.area().is_some() {
        // the engine asks GetArea again for each use.
        if let Some(area) = env.area() {
            env.area_removes(area);
        }
        if let Some(area) = env.area() {
            env.subareas_remove(area);
        }
    }
    env.set_area(None);
    env.set_position([0.0; 3], 1, 1, 0);
}

pub fn add_to_area<L: Life + ?Sized>(env: &mut L, area: u32, at: [f32; 3], flag: u32) -> Result<(), Declined> {
    remove_from_area(env);
    if area == 0 {
        return Ok(());
    }
    env.set_area(Some(area));
    env.set_position(at, 0, 1, 0);
    let Some(held) = env.area() else { return Err(Declined("AddToArea: the area did not take")) };
    env.area_adds(held, flag);
    let Some(held) = env.area() else { return Err(Declined("AddToArea: the area did not take")) };
    env.subareas_append(held);
    Ok(())
}

/// CSWSEncounter::~CSWSEncounter: RemoveFromArea; out of the AI master's lists; with a
/// module, out of its tag table; then the lists given back in the game's order (the creature list
/// the inside list, the shape's points and indices, the spawn points, the spawn list's entries
/// last to first, the fractional CR vector). A list is freed when the game's pointer to it is not
/// NULL: an empty `Vec` here stands for NULL, a list with nothing in it is not told apart. The
/// base classes' destructors (the strings, ~CSWSObject) are the language's.
pub fn destroy<L: Life + ?Sized>(e: &mut Encounter, rt: &mut Runtime, env: &mut L) {
    remove_from_area(env);
    env.ai_remove();
    if env.module() {
        env.lookup_remove();
    }
    if !e.creatures.is_empty() {
        env.free(Freed::Creatures);
        e.creatures.clear();
    }
    env.free(Freed::InsideList);
    rt.inside.clear();
    if !e.points.is_empty() {
        env.free(Freed::Points);
        e.points.clear();
    }
    if !e.indices.is_empty() {
        env.free(Freed::Indices);
        e.indices.clear();
    }
    if !e.spawn_points.is_empty() {
        env.free(Freed::SpawnPoints);
        e.spawn_points.clear();
    }
    for index in (0..rt.spawn_list.len()).rev() {
        env.free(Freed::SpawnEntry(index));
    }
    rt.spawn_list.clear();
    if e.fractional_cr.take().is_some() {
        env.free(Freed::FractionalCr);
    }
}

/// : `base` to the power `n` by squaring, each product rounded to
/// a float; a negative `n` is 1 over the positive
/// power, divided in the double the x87 holds and rounded once.
pub fn power(base: f32, n: i32) -> f32 {
    let (mut base, mut bits, mut result) = (base, n.unsigned_abs(), 1.0f32);
    loop {
        if bits & 1 != 0 {
            result *= base;
        }
        bits >>= 1;
        if bits == 0 {
            break;
        }
        base *= base;
    }
    if n < 0 { (1.0f64 / f64::from(result)) as f32 } else { result }
}

/// The 51 floats the constructor appends to the global list at :
/// for i in 0 to 0x32.
pub fn powers() -> [f32; 51] {
    std::array::from_fn(|i| power(1.5, i as i32))
}

#[cfg(test)]
mod tests;
