//! A head model animates only below its header's head root (AnimateHierarchy opens
//! its gate at the node the model header's points at; src/anim.rs `animated`). PFHC06
//! the female PC's head, points at neck_g (node 6 of rootdummy, torso_g, torsoUpr_g
//! necklwr_g, neck_g), while the body PFBIM points at its root. Played on the head with the
//! body's clock, S_Female03's pause1 holds large keys for rootdummy (+0.1036, -0.0491
//! -0.0257 m at 7.4134 s), which the body's headhook already carries: the head used to take
//! them twice and sat 0.11 m left of the collar on 851NIH. Skipped without a KOTOR II install.

use std::path::PathBuf;

use glam::Vec3;
use tsl_render::anim::{self, Pose};
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};

fn install() -> Option<PathBuf> {
    let dir = std::env::var_os("TSL_DIR").map(PathBuf::from).or_else(tsl_render::steam_install)?;
    dir.join("chitin.key").is_file().then_some(dir)
}

const T: f32 = 7.4134426;

#[test]
fn head_model_animates_below_neck_g_only() {
    let Some(root) = install() else {
        eprintln!("skipped: no KOTOR II install");
        return;
    };
    let mut res = Resources::new(&root, Some("851nih"), DEFAULT_TEXTURE_PACK).unwrap();
    let head_chain = res.model_chain("pfhc06");
    let head = head_chain[0].clone();
    assert_eq!(head.head_root, head.find("neck_g"), "PFHC06's header points at neck_g");
    assert_eq!(head.head_root, Some(6));
    let animation = anim::find_animation(&head_chain, "pause1").expect("a pause1 on the chain").clone();

    // The key the head used to take a second time.
    let key = animation.nodes.iter().find(|n| n.name.eq_ignore_ascii_case("rootdummy")).expect("rootdummy keys");
    let k = anim::sample(key.controller(8).expect("position keys"), T, 3).unwrap();
    assert!((Vec3::new(k[0], k[1], k[2]) - Vec3::new(0.1036, -0.0491, -0.0257)).length() < 3e-3, "{k:?}");

    let rest = Pose::rest(&head);
    let mut pose = rest.clone();
    pose.animate_at(&rest, &head, &animation, T, 1.0);
    for name in ["rootdummy", "torso_g", "torsoUpr_g", "necklwr_g"] {
        let i = head.find(name).unwrap();
        assert_eq!(pose.local[i], rest.local[i], "{name} stays at rest");
        assert!(!anim::animated(&head, i));
    }
    let neck = head.find("neck_g").unwrap();
    assert!(anim::animated(&head, neck));
    assert!(pose.local[neck].1.angle_between(rest.local[neck].1) > 0.02, "neck_g takes its keys");
    let head_g = head.find("head_g").unwrap();
    assert!(anim::animated(&head, head_g));

    // The body points at its root: every node moves.
    let body_chain = res.model_chain("pfbim");
    let body = body_chain[0].clone();
    assert_eq!(body.head_root, Some(0));
    let animation = anim::find_animation(&body_chain, "pause1").expect("body pause1").clone();
    let rest = Pose::rest(&body);
    let mut pose = rest.clone();
    pose.animate_at(&rest, &body, &animation, T, body.animation_scale);
    let i = body.find("rootdummy").unwrap();
    assert!(anim::animated(&body, i));
    assert_ne!(pose.local[i].0, rest.local[i].0, "the body's rootdummy sways");
}
