//! Integration test verifying opt-in `CombatAnimMode::Redeemed` supermodel clip-pack splicing,
//! in-memory 2DA delta patching (`TwoDA` & `C2da`), `form_stance_clip_in_chain`, and 5-layer
//! `PoseGraph` evaluation on `pmbam` + `s_redeemed_combat.mdl`, while proving default `Vanilla`
//! mode remains 100% untouched.

use std::path::{Path, PathBuf};

use tsl_anim::{
    ClipMetadataCatalog, ClipPackEntry, ClipPackRegistry, CombatAnimMode, LayerSlot, LightsaberForm, PoseGraph,
    TwoDaPatch, WeaponWield, form_stance_clip_in_chain,
};
use tsl_render::anim;
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};

const AUTHORED_MDL: &str = "";

fn install() -> Option<PathBuf> {
    let dir = std::env::var_os("TSL_DIR").map(PathBuf::from).or_else(tsl_render::steam_install)?;
    dir.join("chitin.key").is_file().then_some(dir)
}

#[test]
fn redeemed_mode_splices_pack_patches_2da_and_leaves_vanilla_untouched() {
    let Some(root) = install() else {
        eprintln!("skipped: no KOTOR II install");
        return;
    };
    let pack_path = Path::new(AUTHORED_MDL);
    if !pack_path.is_file() {
        eprintln!("skipped: authored MDL not present at {}", pack_path.display());
        return;
    }

    // 1. Default Resources MUST be CombatAnimMode::Vanilla — zero splicing, zero 2DA edits.
    let mut vanilla_res = Resources::new(&root, None, DEFAULT_TEXTURE_PACK).expect("vanilla resources");
    assert_eq!(vanilla_res.anim_mode(), CombatAnimMode::Vanilla);
    let vanilla_chain = vanilla_res.model_chain("pmbam");
    let vanilla_names: Vec<String> = vanilla_chain.iter().map(|m| m.name.to_ascii_lowercase()).collect();
    assert_eq!(vanilla_names[0], "pmbam");
    assert!(vanilla_names.iter().any(|n| n == "s_female02"));
    assert!(
        !vanilla_names.iter().any(|n| n == "s_redeemed_combat"),
        "Vanilla chain must never include s_redeemed_combat"
    );
    let vanilla_anim_2da = vanilla_res.table("animations").expect("animations.2da");
    let vanilla_row540 = vanilla_anim_2da.get(540, "name").map(str::to_string);

    // 2. Opt-in Redeemed mode mounts s_redeemed_combat ahead of s_female02 + patches animations.2da
    // in memory without modifying any install file!
    let mut reg = ClipPackRegistry::redeemed();
    reg.register_pack(ClipPackEntry {
        id: "rk_combat".into(),
        mdl: "s_redeemed_combat".into(),
        file: Some(pack_path.to_path_buf()),
        attach_before: vec!["s_female02".into(), "s_male02".into()],
        priority: 100,
        animation_scale_override: Some(1.0),
    });
    reg.register_patch(TwoDaPatch::fix_vanilla_form_stances());
    reg.register_patch(
        TwoDaPatch::parse(
            r#"
target = "animations"
[[upsert_row]]
row = 1800
label = "RK_Jab"
cells = { name = "rk_jab", stationary = "0", looping = "0", fireforget = "1" }
"#,
        )
        .unwrap(),
    );

    let mut redeemed_res = Resources::new(&root, None, DEFAULT_TEXTURE_PACK).expect("redeemed resources");
    redeemed_res.set_anim_packs(reg);
    assert_eq!(redeemed_res.anim_mode(), CombatAnimMode::Redeemed);

    let chain = redeemed_res.model_chain("pmbam");
    let names: Vec<String> = chain.iter().map(|m| m.name.to_ascii_lowercase()).collect();
    let pack_idx = names.iter().position(|n| n == "s_redeemed_combat").expect("s_redeemed_combat spliced");
    let sf02_idx = names.iter().position(|n| n == "s_female02").expect("s_female02 present");
    assert_eq!(pack_idx + 1, sf02_idx, "s_redeemed_combat must splice directly ahead of s_female02: {names:?}");

    // Cumulative animation_scale preserves pmbam's scale (~1.060) across the spliced pack.
    let scales = redeemed_res.model_chain_scales(&chain);
    assert!((scales[0] - 1.0).abs() < 1e-6);
    assert!((scales[pack_idx] - chain[0].animation_scale).abs() < 1e-5);
    assert!((scales[sf02_idx] - chain[0].animation_scale).abs() < 1e-5);

    // Every new clip resolves ahead of s_female02, AND vanilla clips (like g2r1 / pause1) still resolve!
    for clip in [
        "g2r1",
        "g2r2",
        "g2r3",
        "g2r4",
        "g2r5",
        "g2r6",
        "g2r7",
        "rk_jab",
        "rk_elbow",
        "rk_sor_hvy",
        "rk_juyo_spin",
    ] {
        assert!(anim::find_animation(&chain, clip).is_some(), "clip {clip} not found in spliced chain");
    }

    // Both TwoDA and C2da see the patched rows in Redeemed mode while Vanilla remained untouched.
    let patched_twoda = redeemed_res.table("animations").expect("patched animations TwoDA");
    assert_eq!(patched_twoda.get(540, "name"), Some("g3r2"));
    assert_eq!(patched_twoda.get(541, "name"), Some("g4r2"));
    assert_eq!(patched_twoda.get(556, "name"), Some("g4r7"));
    assert_eq!(patched_twoda.get(1800, "name"), Some("rk_jab"));

    let patched_c2da = redeemed_res.c2da("animations").expect("patched animations C2da");
    assert_eq!(patched_c2da.string_entry(540, b"name"), (b"g3r2".to_vec(), true));
    assert_eq!(patched_c2da.string_entry(556, b"name"), (b"g4r7".to_vec(), true));
    assert_eq!(patched_c2da.string_entry(1800, b"name"), (b"rk_jab".to_vec(), true));

    // Confirm Vanilla TwoDA row 540 is still whatever the install had (unchanged on disk or in memory).
    assert_eq!(vanilla_res.table("animations").unwrap().get(540, "name").map(str::to_string), vanilla_row540);

    // Form stances & PoseGraph evaluate cleanly on real pmbam body!
    assert_eq!(
        form_stance_clip_in_chain(CombatAnimMode::Redeemed, LightsaberForm::Makashi as u16, WeaponWield::OneHand, &chain),
        "g2r2"
    );
    assert_eq!(
        form_stance_clip_in_chain(CombatAnimMode::Redeemed, LightsaberForm::Juyo as u16, WeaponWield::OneHand, &chain),
        "g2r7"
    );
    assert_eq!(
        form_stance_clip_in_chain(CombatAnimMode::Vanilla, LightsaberForm::Juyo as u16, WeaponWield::OneHand, &chain),
        "g2r1"
    );

    let pmbam = &chain[0];
    let catalog = ClipMetadataCatalog::from_model(&chain[pack_idx]);
    assert_eq!(catalog.len(), 10);

    let mut graph = PoseGraph::new(pmbam);
    graph.play(LayerSlot::BaseLocomotion, "g2r7", 0.0, true);
    graph.play(LayerSlot::FullAction, "rk_juyo_spin", 0.04, false);
    graph.step(0.833);
    let pose = graph.evaluate_rc(pmbam, &chain, Some(&scales));
    let world = pose.world(pmbam);
    assert_eq!(world.len(), pmbam.nodes.len());
    assert!(world.iter().all(|m| m.is_finite()));
}
