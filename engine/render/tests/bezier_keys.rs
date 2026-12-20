//! Bezier position keys on the real install: 501ONDf's animloop1 flies its ships along Bezier
//! segments (column byte 0x13: key = value, in tangent, out tangent), which reads
//! with cubic through P0, P0 + out(P0), P1 + in(P1), P1 (src/material_anim.rs
//! `bezier`; src/anim.rs `sample` sends every Bezier float and vector there). Skipped without a
//! KOTOR II install.

use std::path::PathBuf;

use tsl_render::anim;
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};

fn install() -> Option<PathBuf> {
    let dir = std::env::var_os("TSL_DIR").map(PathBuf::from).or_else(tsl_render::steam_install)?;
    dir.join("chitin.key").is_file().then_some(dir)
}

/// lil_ships05's position keys at 6.66667 s and 13.3333 s, as 501ONDf.mdl stores them:
/// key 1 = (-281.942, -49.714, 22.0446), out (-94.5383, 0, 0);
/// key 2 = (-567.23, -24.0284, 10.7721), in (78.3015, -22.109, 0).
/// Half way (10 s) the cubic is (P0 + 3 C0 + 3 C1 + P1) / 8: x = (-281.942 + 3 (-376.4803)
/// + 3 (-488.9285) - 567.23) / 8 = -430.675, against -424.586 on the straight line between
/// the keys; y = (-49.714 + 3 (-49.714) + 3 (-46.1374) - 24.0284) / 8 = -45.162 (-36.871
/// linear).
#[test]
fn ships_fly_501ondf_bezier_segments() {
    let Some(root) = install() else {
        eprintln!("skipped: no KOTOR II install");
        return;
    };
    let mut res = Resources::new(&root, Some("501ond"), DEFAULT_TEXTURE_PACK).unwrap();
    let chain = res.model_chain("501ONDf");
    let animation = anim::find_animation(&chain, "animloop1").expect("501ONDf animloop1");
    let node = animation.nodes.iter().find(|n| n.name.eq_ignore_ascii_case("lil_ships05")).expect("lil_ships05");
    let c = node.controllers.iter().find(|c| c.kind == 8).expect("its position keys");
    assert_eq!(c.columns, 0x13, "Bezier vector keys");
    // The keys themselves.
    let at = |t: f32| anim::sample(c, t, 3).unwrap();
    let k1 = at(6.66667);
    assert!((k1[0] + 281.942).abs() < 1e-3 && (k1[1] + 49.714).abs() < 1e-3, "{k1:?}");
    // Half way: the cubic, not the line.
    let mid = at(10.0);
    assert!((mid[0] + 430.675).abs() < 0.01, "x {}", mid[0]);
    assert!((mid[1] + 45.162).abs() < 0.01, "y {}", mid[1]);
    // z: P0 22.0446, out 0; P1 10.7721, in 0: smoothstep half way = the mean.
    assert!((mid[2] - 16.40835).abs() < 1e-3, "z {}", mid[2]);
}
