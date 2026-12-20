//! The area's walkmesh: tsl-walkmesh's `Area` from the rooms' .wok files, one per room of the
//! layout in layout order, used as stored (they are already in area coordinates), with the
//! material masks of surfacemat.2da.

use tsl_formats::Result;
use tsl_formats::bwm::Walkmesh;
use tsl_formats::lyt::Layout;
use tsl_walkmesh::{Area, SurfaceMaterials};

use crate::area::err;
use crate::resources::{Resources, restype};

/// The walkmesh of the area `layout` lays out, as CSWSArea loads it.
pub fn load(res: &mut Resources, layout: &Layout) -> Result<Area> {
    let table = res.table("surfacemat").ok_or_else(|| err("no surfacemat.2da"))?;
    let materials = SurfaceMaterials::from_2da(&table);
    Area::new(layout, materials, |room| res.resman.read(room.as_str(), restype("wok"))?.map(|data| Walkmesh::parse(&data)).transpose())
}
