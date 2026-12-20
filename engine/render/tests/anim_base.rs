//! The anim base's highlight and alpha on a real scene (src/animbase.rs `SceneGob`, CSWCAnimBase::
//! Hilite, SetAlpha, RefreshHilite ): the creature's Gob material and
//! the Gobs attached to it. Skipped without a KOTOR II install.

use std::path::PathBuf;

use tsl_render::area::{Area, ObjectKind};
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};
use tsl_render::scene::Scene;

fn install() -> Option<PathBuf> {
    let dir = std::env::var_os("TSL_DIR").map(PathBuf::from).or_else(tsl_render::steam_install)?;
    dir.join("chitin.key").is_file().then_some(dir)
}

#[test]
fn hilite_tints_the_creature_and_what_it_wears() {
    let Some(root) = install() else { return };
    let mut res = Resources::new(&root, Some("301nar"), DEFAULT_TEXTURE_PACK).unwrap();
    let area = Area::load(&mut res, "301nar", true).unwrap();
    let mut scene = Scene::build(&mut res, &area, 3.0);
    let kids = |scene: &Scene, body: usize| -> Vec<usize> { (0..scene.instances.len()).filter(|&i| scene.instances[i].attach.is_some_and(|(p, _)| p == body)).collect() };
    let body = (0..scene.instances.len())
        .find(|&i| scene.instances[i].placed.kind == ObjectKind::Creature && scene.instances[i].attach.is_none() && !kids(&scene, i).is_empty())
        .expect("a creature with a head");
    let attached = kids(&scene, body);
    // Nothing set: the constructor's material.
    assert!(scene.instances[body].gob.material.is_plain());
    // Slot 3 green: the colour is the illumination and the shift, at alpha 1; the head follows.
    assert!(scene.hilite(body, [0.0, 1.0, 0.0], 3, 1));
    for &i in std::iter::once(&body).chain(attached.iter()) {
        let m = scene.instances[i].gob.material;
        assert_eq!((m.shift, m.illuminate, m.colour, m.illumination, m.alpha), (1, 1, [0.0, 1.0, 0.0], [0.0, 1.0, 0.0], 1.0));
    }
    // The stealth fade keeps the slot's colour and changes only the alpha.
    assert!(scene.set_alpha(body, 0.25));
    let m = scene.instances[body].gob.material;
    assert_eq!((m.colour, m.illumination, m.alpha), ([0.0, 1.0, 0.0], [0.0, 1.0, 0.0], 0.25));
    assert_eq!(scene.instances[body].gob.alpha, 0.25);
    // Taking the highlight away leaves white at the kept alpha and no illumination, both flags still set.
    assert!(scene.unhilite(body, 3));
    let m = scene.instances[body].gob.material;
    assert_eq!((m.shift, m.illuminate, m.colour, m.illumination, m.alpha), (1, 1, [1.0; 3], [0.0; 3], 0.25));
    // Slot 5 doesn't exist.
    assert!(!scene.hilite(body, [1.0; 3], 5, 0));
    // An instance that isn't there.
    assert!(!scene.hilite(usize::MAX, [1.0; 3], 0, 0));
}
