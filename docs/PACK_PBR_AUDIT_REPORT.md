# Project Redemption -- Binary GLB & Custom Texture PBR Audit Report

- **Audited Repo Revision:** `335b43b` (`tools/qa/audit_pack_pbr.py`)
- **Total `pack/models/*.glb` Audited:** `202` (`65` git-tracked + `137` gitignored local pack models)
- **In-Flight Wave 7A / 7B Baseline:** Wave 7A (`wave7a-lanec-integrated` @ `38635e7`, 17 GLBs) and Wave 7B (`wave7b-lanec-integrated` @ `8c86cf0`, 20 GLBs) were independently pre-verified with **0 non-exempt PBR failures**, **0 emissive bloom violations**, and **100% POT embedded maps**.
- **Exemption Policy:** Collision/invisible volumes, translucent `BLEND` glass/canopies/forcefields/water/mist/beams/vials, and explicitly named small indicator LEDs/lights/screens/holos/signs are exempt from mandatory `BC + MR + NM` structural map checks (reported per asset in `Exempt`), while **ALL** materials (exempt and non-exempt) remain subject to Class C bloom-safe emissive limits (`emissiveFactor <= 0.74`, `KHR_materials_emissive_strength <= 1.0`).

## 1. Executive Summary

| Metric / Failure Class | Count | Share | Severity / Rule |
|---|---:|---:|---|
| Total GLBs Audited | 202 | 100.0% | `65` tracked / `137` local pack |
| Zero-Blocker Clean GLBs | 73 | 36.1% | `64` zero-issue + `9` warn-only |
| Flagged GLBs (Any BLOCKER) | 129 | 63.9% | Fails `--strict` gate |
| **Class A** (Missing `BC` / Flat Untextured Primary Material) | 4 | 2.0% | CRITICAL BLOCKER |
| **Class B** (Missing `MR` and/or `NM` on Primary Material) | 53 | 26.2% | HIGH BLOCKER (`+27` flat dummy map WARN) |
| **Class C** (Emissive Bloom: `emissiveFactor > 0.74` or `emissiveStrength > 1.0`) | 108 | 53.5% | BLOOM BLOCKER |
| **Class D** (UV Winding / Non-POT / Oversized / Corrupt) | 61 | 30.2% | HYGIENE BLOCKER (`53` inverted UV, `17` non-POT) |

## 2. Grouped Remediation Batches (Mapped to `tools/assets/build_*.py`)

### Batch 1: Ebon Hawk Interior & Props (5 flagged GLBs | Classes: `B,C`)

- **Builder Scripts:** `tools/assets/build_ebon_exterior.py`, `tools/assets/build_ebon_hawk_props.py`, `tools/assets/build_ebon_hawk_security.py`
- **Failure Breakdown:** Class B=2, Class C=4

| GLB | Tracked | Classes | Key Blockers | Builder |
|---|---|---|---|---|
| `pr_ebon_cockpit_hull.glb` | local | `C` | EMISSIVE_BLOOM_VIOLATION(3) | `tools/assets/build_ebon_hawk_props.py` |
| `pr_ebon_cockpit_seats.glb` | local | `C` | EMISSIVE_BLOOM_VIOLATION(2) | `tools/assets/build_ebon_hawk_props.py` |
| `pr_ebon_exterior.glb` | yes | `B` | MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_ebon_exterior.py` |
| `pr_ebon_nav_seats.glb` | local | `C` | EMISSIVE_BLOOM_VIOLATION(2) | `tools/assets/build_ebon_hawk_props.py` |
| `pr_ebon_sec_comp.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(5); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_ebon_hawk_props.py` (+1) |

### Batch 2: Czerka Office, Cubicles & Market Stalls (8 flagged GLBs | Classes: `B,C,D`)

- **Builder Scripts:** `tools/assets/build_czerka_office_overhaul.py`, `tools/assets/build_nar_shaddaa_assets.py`, `tools/assets/build_phase_a_glb.py`, `tools/assets/build_phase_b_glb.py`, `tools/assets/build_telos_props.py`
- **Failure Breakdown:** Class B=5, Class C=8, Class D=5

| GLB | Tracked | Classes | Key Blockers | Builder |
|---|---|---|---|---|
| `pr_bm_stall.glb` | local | `B,C,D` | EMISSIVE_BLOOM_VIOLATION(5); INVERTED_UV_WINDING(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_phase_b_glb.py` |
| `pr_cz_cubicle_farm.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(3); MISSING_MR_TEXTURE(6); MISSING_NM_TEXTURE(6) | `tools/assets/build_czerka_office_overhaul.py` |
| `pr_cz_lorso_office.glb` | local | `B,C,D` | EMISSIVE_BLOOM_VIOLATION(3); MISSING_MR_TEXTURE(2); MISSING_NM_TEXTURE(2); NON_POT_TEXTURE(3) | `tools/assets/build_czerka_office_overhaul.py` |
| `pr_cz_mainframe_datacenter.glb` | local | `C` | EMISSIVE_BLOOM_VIOLATION(5) | `tools/assets/build_czerka_office_overhaul.py` |
| `pr_nar_reclaimed_stall.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(2); INVERTED_UV_WINDING(1) | `tools/assets/build_nar_shaddaa_assets.py` |
| `pr_nar_stall_arm.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(4); INVERTED_UV_WINDING(1) | `tools/assets/build_phase_a_glb.py` |
| `pr_nar_stall_sp.glb` | local | `B,C,D` | EMISSIVE_BLOOM_VIOLATION(5); INVERTED_UV_WINDING(1); MISSING_MR_TEXTURE(3); MISSING_NM_TEXTURE(3) | `tools/assets/build_phase_a_glb.py` |
| `pr_tel_czerka_sign.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_telos_props.py` |

### Batch 3: Weapons & Lightsabers (Emissive / PBR Pass) (19 flagged GLBs | Classes: `B,C`)

- **Builder Scripts:** `tools/assets/build_melee_weapons_glb.py`
- **Failure Breakdown:** Class B=18, Class C=19

| GLB | Tracked | Classes | Key Blockers | Builder |
|---|---|---|---|---|
| `pr_wpn_forcepike.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(2); MISSING_MR_TEXTURE(2); MISSING_NM_TEXTURE(2) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_plasma_torch.glb` | local | `C` | EMISSIVE_BLOOM_VIOLATION(1) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_qtrstaff_electro.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_stunbaton.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(2); MISSING_MR_TEXTURE(2); MISSING_NM_TEXTURE(2) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_stunbaton_heavy.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(2); MISSING_MR_TEXTURE(2); MISSING_NM_TEXTURE(2) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_vibro_double.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_vibro_double_sith.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_vibro_double_trand.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_vibro_double_zhaboka.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_vibroblade.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_vibroblade_elite.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_vibroblade_zabrak.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_vibrocutter.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_vibrosword.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_vibrosword_ancient.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_vibrosword_echani.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_vibrosword_mando.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_vibrosword_sith.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_melee_weapons_glb.py` |
| `pr_wpn_waraxe_arggarok.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_melee_weapons_glb.py` |

### Batch 4: Citadel Station, Off-Grid & TSF Props (12 flagged GLBs | Classes: `C`)

- **Builder Scripts:** `tools/assets/build_citadel_offgrid_modules.py`, `tools/assets/build_citadel_vehicles.py`, `tools/assets/build_citadel_yard.py`, `tools/assets/build_tsf_back_offices.py`
- **Failure Breakdown:** Class C=12

| GLB | Tracked | Classes | Key Blockers | Builder |
|---|---|---|---|---|
| `pr_cit_aegis4.glb` | yes | `C` | EMISSIVE_BLOOM_VIOLATION(1) | `tools/assets/build_citadel_vehicles.py` (+1) |
| `pr_cit_cx9.glb` | yes | `C` | EMISSIVE_BLOOM_VIOLATION(1) | `tools/assets/build_citadel_vehicles.py` (+1) |
| `pr_cit_mod063.glb` | yes | `C` | EMISSIVE_BLOOM_VIOLATION(4) | `tools/assets/build_citadel_offgrid_modules.py` |
| `pr_cit_mod099.glb` | yes | `C` | EMISSIVE_BLOOM_VIOLATION(4) | `tools/assets/build_citadel_offgrid_modules.py` |
| `pr_cit_mod118.glb` | yes | `C` | EMISSIVE_BLOOM_VIOLATION(5) | `tools/assets/build_citadel_offgrid_modules.py` |
| `pr_cit_mod132.glb` | yes | `C` | EMISSIVE_BLOOM_VIOLATION(4) | `tools/assets/build_citadel_offgrid_modules.py` |
| `pr_cit_ts40.glb` | yes | `C` | EMISSIVE_BLOOM_VIOLATION(1) | `tools/assets/build_citadel_vehicles.py` (+1) |
| `pr_cit_verdant7.glb` | yes | `C` | EMISSIVE_BLOOM_VIOLATION(1) | `tools/assets/build_citadel_vehicles.py` (+1) |
| `pr_cit_viperk.glb` | yes | `C` | EMISSIVE_BLOOM_VIOLATION(1) | `tools/assets/build_citadel_vehicles.py` (+1) |
| `pr_cit_yard.glb` | yes | `C` | EMISSIVE_BLOOM_VIOLATION(4) | `tools/assets/build_citadel_yard.py` |
| `pr_tsf_arch_glb.glb` | yes | `C` | EMISSIVE_BLOOM_VIOLATION(2) | `tools/assets/build_tsf_back_offices.py` |
| `pr_tsf_wing_glb.glb` | yes | `C` | EMISSIVE_BLOOM_VIOLATION(3) | `tools/assets/build_tsf_back_offices.py` |

### Batch 5: Telos Surface, Atrium Flora & Polar Plateau (24 flagged GLBs | Classes: `A,B,C,D`)

- **Builder Scripts:** `tools/assets/build_cantina_bar_props.py`, `tools/assets/build_env_tombs_props.py`, `tools/assets/build_polar_academy_262tel.py`, `tools/assets/build_telos_dxun_flora.py`, `tools/assets/build_telos_polar_door.py`, `tools/assets/build_telos_props.py`, `tools/assets/build_telos_surface_swoop.py`, `tools/build_telos_ring_models.py`
- **Failure Breakdown:** Class A=1, Class B=15, Class C=17, Class D=1

| GLB | Tracked | Classes | Key Blockers | Builder |
|---|---|---|---|---|
| `pr_env_bed_cot.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(1); INVERTED_UV_WINDING(1); NON_POT_TEXTURE(3) | `tools/assets/build_env_tombs_props.py` (+1) |
| `pr_ring_door.glb` | local | `A,B,C` | EMISSIVE_BLOOM_VIOLATION(2); MISSING_BC_TEXTURE(2); MISSING_MR_TEXTURE(6); MISSING_NM_TEXTURE(6) | `tools/build_telos_ring_models.py` |
| `pr_ring_screen.glb` | local | `C` | EMISSIVE_BLOOM_VIOLATION(2) | `tools/build_telos_ring_models.py` |
| `pr_tel_acad_holocron_sith.glb` | yes | `C` | EMISSIVE_BLOOM_VIOLATION(1) | `tools/assets/build_polar_academy_262tel.py` |
| `pr_tel_alien_planter_low.glb` | local | `B` | MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_telos_props.py` |
| `pr_tel_alien_planter_tall.glb` | local | `B` | MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_telos_props.py` |
| `pr_tel_bachaani.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_telos_props.py` |
| `pr_tel_cantina_bar_hw.glb` | local | `C` | EMISSIVE_BLOOM_VIOLATION(3) | `tools/assets/build_cantina_bar_props.py` |
| `pr_tel_comm_console.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(2); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_telos_props.py` |
| `pr_tel_double_bed.glb` | local | `C` | EMISSIVE_BLOOM_VIOLATION(1) | `tools/assets/build_telos_props.py` |
| `pr_tel_force_cage.glb` | local | `B` | MISSING_MR_TEXTURE(2); MISSING_NM_TEXTURE(2) | `tools/assets/build_telos_props.py` |
| `pr_tel_force_cage_bare.glb` | local | `B` | MISSING_MR_TEXTURE(2); MISSING_NM_TEXTURE(2) | `tools/assets/build_telos_props.py` |
| `pr_tel_ith_bookcase.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(2); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_telos_props.py` |
| `pr_tel_ith_chodo_sanctuary.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_telos_dxun_flora.py` |
| `pr_tel_ith_court_gardens.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_telos_dxun_flora.py` |
| `pr_tel_ith_reception_garden.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_telos_dxun_flora.py` |
| `pr_tel_ith_vivarium_flora.glb` | local | `B` | MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_telos_props.py` |
| `pr_tel_ith_vivarium_lab.glb` | local | `B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_telos_dxun_flora.py` |
| `pr_tel_planter_large.glb` | local | `C` | EMISSIVE_BLOOM_VIOLATION(1) | `tools/assets/build_telos_props.py` |
| `pr_tel_polar_door.glb` | yes | `C` | EMISSIVE_BLOOM_VIOLATION(1) | `tools/assets/build_telos_polar_door.py` |
| `pr_tel_potted_plant.glb` | local | `B` | MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_telos_props.py` |
| `pr_tel_potted_urn.glb` | local | `B` | MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_telos_props.py` |
| `pr_tel_reception_desk.glb` | local | `C` | EMISSIVE_BLOOM_VIOLATION(1) | `tools/assets/build_telos_props.py` |
| `pr_tel_surf_swoop.glb` | yes | `C` | EMISSIVE_BLOOM_VIOLATION(4) | `tools/assets/build_telos_surface_swoop.py` |

### Batch 7: Planet Remasters (Nar Shaddaa / Onderon / Dxun / Malachor / Korriban / Dantooine) (11 flagged GLBs | Classes: `B,C,D`)

- **Builder Scripts:** `tools/assets/build_nar_shaddaa_assets.py`, `tools/assets/build_phase_a_glb.py`, `tools/assets/build_phase_b_glb.py`
- **Failure Breakdown:** Class B=2, Class C=11, Class D=11

| GLB | Tracked | Classes | Key Blockers | Builder |
|---|---|---|---|---|
| `pr_nar_bounty_kiosk.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(4); INVERTED_UV_WINDING(1) | `tools/assets/build_nar_shaddaa_assets.py` |
| `pr_nar_bz_arch.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(5); INVERTED_UV_WINDING(1) | `tools/assets/build_phase_a_glb.py` |
| `pr_nar_bz_crates.glb` | local | `B,C,D` | EMISSIVE_BLOOM_VIOLATION(3); INVERTED_UV_WINDING(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_phase_a_glb.py` |
| `pr_nar_cable_arch.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(2); INVERTED_UV_WINDING(1) | `tools/assets/build_nar_shaddaa_assets.py` |
| `pr_nar_holo_billboard.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(3); INVERTED_UV_WINDING(1) | `tools/assets/build_nar_shaddaa_assets.py` |
| `pr_nar_neon_marquee.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(3); INVERTED_UV_WINDING(1) | `tools/assets/build_nar_shaddaa_assets.py` |
| `pr_nar_neon_pillar.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(3); INVERTED_UV_WINDING(1) | `tools/assets/build_nar_shaddaa_assets.py` |
| `pr_nar_shanty_awning.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(1); INVERTED_UV_WINDING(1) | `tools/assets/build_nar_shaddaa_assets.py` |
| `pr_nar_speeder.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(3); INVERTED_UV_WINDING(1) | `tools/assets/build_nar_shaddaa_assets.py` |
| `pr_nar_vent_stack.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(2); INVERTED_UV_WINDING(1) | `tools/assets/build_nar_shaddaa_assets.py` |
| `pr_ond_stage.glb` | local | `B,C,D` | EMISSIVE_BLOOM_VIOLATION(6); INVERTED_UV_WINDING(1); MISSING_MR_TEXTURE(3); MISSING_NM_TEXTURE(2) | `tools/assets/build_phase_b_glb.py` |

### Batch 8: Shared Environment Overhaul Props (33 flagged GLBs | Classes: `B,C,D`)

- **Builder Scripts:** `tools/assets/build_env_furniture_tech.py`, `tools/assets/build_env_overhaul_glb.py`, `tools/assets/build_env_tombs_props.py`
- **Failure Breakdown:** Class B=1, Class C=24, Class D=33

| GLB | Tracked | Classes | Key Blockers | Builder |
|---|---|---|---|---|
| `pr_env_bench.glb` | local | `D` | INVERTED_UV_WINDING(1) | `tools/assets/build_env_tombs_props.py` |
| `pr_env_cantina_mug.glb` | local | `B,D` | INVERTED_UV_WINDING(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_env_tombs_props.py` |
| `pr_env_cantina_tbl.glb` | local | `D` | INVERTED_UV_WINDING(1) | `tools/assets/build_env_overhaul_glb.py` |
| `pr_env_chair_cantina.glb` | local | `D` | INVERTED_UV_WINDING(1) | `tools/assets/build_env_furniture_tech.py` |
| `pr_env_chair_exec.glb` | local | `D` | INVERTED_UV_WINDING(1) | `tools/assets/build_env_furniture_tech.py` |
| `pr_env_comm_panel.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(3); INVERTED_UV_WINDING(1) | `tools/assets/build_env_furniture_tech.py` |
| `pr_env_comp_pnl.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(3); NON_POT_TEXTURE(2) | `tools/assets/build_env_overhaul_glb.py` |
| `pr_env_crate.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(1); INVERTED_UV_WINDING(1); NON_POT_TEXTURE(3) | `tools/assets/build_env_overhaul_glb.py` |
| `pr_env_ex_desk.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(2); INVERTED_UV_WINDING(1) | `tools/assets/build_env_furniture_tech.py` |
| `pr_env_file_cabinet.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(1); INVERTED_UV_WINDING(1); NON_POT_TEXTURE(3) | `tools/assets/build_env_furniture_tech.py` |
| `pr_env_fuel_barrel.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(1); INVERTED_UV_WINDING(1); NON_POT_TEXTURE(3) | `tools/assets/build_env_overhaul_glb.py` |
| `pr_env_gen_table.glb` | local | `D` | INVERTED_UV_WINDING(1) | `tools/assets/build_env_tombs_props.py` |
| `pr_env_info_terminal.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(2); INVERTED_UV_WINDING(1) | `tools/assets/build_env_furniture_tech.py` |
| `pr_env_kolto.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(4); NON_POT_TEXTURE(4) | `tools/assets/build_env_overhaul_glb.py` |
| `pr_env_kolto_tank.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(4); NON_POT_TEXTURE(7) | `tools/assets/build_env_overhaul_glb.py` |
| `pr_env_lab_bench.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(1); INVERTED_UV_WINDING(1) | `tools/assets/build_env_tombs_props.py` |
| `pr_env_lab_station.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(4); NON_POT_TEXTURE(7) | `tools/assets/build_env_overhaul_glb.py` |
| `pr_env_locker.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(2); INVERTED_UV_WINDING(1); NON_POT_TEXTURE(3) | `tools/assets/build_env_overhaul_glb.py` |
| `pr_env_locker_tall.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(1); INVERTED_UV_WINDING(1); NON_POT_TEXTURE(3) | `tools/assets/build_env_furniture_tech.py` |
| `pr_env_med_canister.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(1); INVERTED_UV_WINDING(1); NON_POT_TEXTURE(3) | `tools/assets/build_env_tombs_props.py` |
| `pr_env_metal_case.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(1); INVERTED_UV_WINDING(1) | `tools/assets/build_env_overhaul_glb.py` |
| `pr_env_metal_crate.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(1); INVERTED_UV_WINDING(1) | `tools/assets/build_env_overhaul_glb.py` |
| `pr_env_nil_locker.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(1); INVERTED_UV_WINDING(1) | `tools/assets/build_env_furniture_tech.py` |
| `pr_env_office_desk.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(1); INVERTED_UV_WINDING(1) | `tools/assets/build_env_furniture_tech.py` |
| `pr_env_plasteel_cyl.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(2); NON_POT_TEXTURE(3) | `tools/assets/build_env_overhaul_glb.py` |
| `pr_env_pwr_conduit.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(2); INVERTED_UV_WINDING(1) | `tools/assets/build_env_furniture_tech.py` |
| `pr_env_shelf_rack.glb` | local | `D` | INVERTED_UV_WINDING(1); NON_POT_TEXTURE(9) | `tools/assets/build_env_furniture_tech.py` |
| `pr_env_sith_casket.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(1); INVERTED_UV_WINDING(1) | `tools/assets/build_env_tombs_props.py` |
| `pr_env_sith_monument.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(1); INVERTED_UV_WINDING(1) | `tools/assets/build_env_tombs_props.py` |
| `pr_env_sith_obelisk.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(1); INVERTED_UV_WINDING(1) | `tools/assets/build_env_tombs_props.py` |
| `pr_env_tomb_amphora.glb` | local | `D` | INVERTED_UV_WINDING(1) | `tools/assets/build_env_tombs_props.py` |
| `pr_env_tomb_urn.glb` | local | `D` | INVERTED_UV_WINDING(1) | `tools/assets/build_env_tombs_props.py` |
| `pr_env_workbench.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(2); NON_POT_TEXTURE(4) | `tools/assets/build_env_overhaul_glb.py` |

### Batch 9: Characters, Companions & Droids (2 flagged GLBs | Classes: `B`)

- **Builder Scripts:** `tools/assets/build_companion_brianna_pbr.py`, `tools/assets/build_companion_mikal_pbr.py`
- **Failure Breakdown:** Class B=2

| GLB | Tracked | Classes | Key Blockers | Builder |
|---|---|---|---|---|
| `pr_npc_brianna.glb` | yes | `B` | MISSING_NM_TEXTURE(3) | `tools/assets/build_companion_brianna_pbr.py` |
| `pr_npc_mikal.glb` | yes | `B` | MISSING_NM_TEXTURE(3) | `tools/assets/build_companion_mikal_pbr.py` |

### Batch 10: General Pack Models & Legacy Props (15 flagged GLBs | Classes: `A,B,C,D`)

- **Builder Scripts:** `tools/assets/build_env_261_snowscape.py`, `tools/assets/build_env_dist_rift.py`, `tools/assets/build_furnace_boss_glb.py`, `tools/assets/build_malachor_emperor_threshold.py`, `tools/assets/build_officer_meilin_korr.py`, `tools/assets/build_phase_a_glb.py`, `tools/assets/build_phase_b_glb.py`, `tools/assets/build_phase_bcd_voices.py` (+6 more)
- **Failure Breakdown:** Class A=3, Class B=8, Class C=13, Class D=11

| GLB | Tracked | Classes | Key Blockers | Builder |
|---|---|---|---|---|
| `pr_261_snowscape.glb` | local | `C` | EMISSIVE_BLOOM_VIOLATION(1) | `tools/assets/build_env_261_snowscape.py` |
| `pr_dist_rift.glb` | local | `B,C,D` | EMISSIVE_BLOOM_VIOLATION(3); INVERTED_UV_WINDING(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1); NON_POT_TEXTURE(1) | `tools/assets/build_env_dist_rift.py` (+1) |
| `pr_emp_throne.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(3); INVERTED_UV_WINDING(1) | `tools/assets/build_malachor_emperor_threshold.py` (+1) |
| `pr_exc_cargo_bay.glb` | local | `A,B,C` | EMISSIVE_BLOOM_VIOLATION(5); MISSING_BC_TEXTURE(1); MISSING_MR_TEXTURE(6); MISSING_NM_TEXTURE(6) | `tools/build_exchange_frigate_model.py` |
| `pr_flight_deck.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(2); INVERTED_UV_WINDING(1) | `tools/assets/build_phase_bcd_voices.py` (+1) |
| `pr_furnace_boss.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(4); INVERTED_UV_WINDING(1) | `tools/assets/build_furnace_boss_glb.py` |
| `pr_gh_clone_pod.glb` | local | `B,C,D` | EMISSIVE_BLOOM_VIOLATION(5); INVERTED_UV_WINDING(1); MISSING_MR_TEXTURE(3); MISSING_NM_TEXTURE(2) | `tools/assets/build_phase_b_glb.py` |
| `pr_holonet_kiosk.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(3); INVERTED_UV_WINDING(1) | `tools/assets/build_phase_a_glb.py` |
| `pr_npc_meilin_korr.glb` | yes | `B` | MISSING_NM_TEXTURE(3) | `tools/assets/build_officer_meilin_korr.py` |
| `pr_pir_beacon.glb` | local | `B,C,D` | EMISSIVE_BLOOM_VIOLATION(3); INVERTED_UV_WINDING(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_phase_b_glb.py` (+1) |
| `pr_pit_pylon.glb` | local | `C,D` | EMISSIVE_BLOOM_VIOLATION(3); INVERTED_UV_WINDING(1) | `tools/assets/build_phase_a_glb.py` |
| `pr_sera_vane.glb` | local | `D` | INVERTED_UV_WINDING(1) | - |
| `pr_swoop_paddock.glb` | local | `A,B,C` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_BC_TEXTURE(4); MISSING_MR_TEXTURE(4); MISSING_NM_TEXTURE(4) | `tools/assets/build_swoop_paddock_glb.py` (+1) |
| `pr_swp_monitor.glb` | local | `A,B,C,D` | EMISSIVE_BLOOM_VIOLATION(1); MISSING_BC_TEXTURE(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1); NON_POT_TEXTURE(1) | `tools/assets/build_swoop_paddock_glb.py` |
| `pr_tact_holo.glb` | local | `B,C,D` | EMISSIVE_BLOOM_VIOLATION(3); INVERTED_UV_WINDING(1); MISSING_MR_TEXTURE(1); MISSING_NM_TEXTURE(1) | `tools/assets/build_phase_bcd_voices.py` (+1) |

## 3. Custom Texture Directory Audit (`pack/textures/` & `assets/`)

| Tree | Total Files | Valid | Corrupt | Skyboxes | UI / Atlas / QA | PBR Surface Files | PBR Stems (Full BC+N+MR / BC+N / BC-only) | Non-POT PBR |
|---|---:|---:|---:|---:|---:|---:|---|---:|
| `pack/textures` | 230 | 230 | 0 | 14 | 5 | 211 | 8 / 6 / 175 (of 189) | 0 |
| `assets` | 2928 | 2928 | 0 | 180 | 2731 | 17 | 0 / 0 / 17 (of 17) | 0 |

- **`pack/textures` Incomplete PBR Map Stems (181):** `pack/textures/overrides/203tell__dan_grss (albedo only, missing normal+mr)`, `pack/textures/overrides/203tell__grass (albedo only, missing normal+mr)`, `pack/textures/overrides/203tell__tel_flwr (albedo only, missing normal+mr)`, `pack/textures/overrides/203tell__tel_nelp (albedo only, missing normal+mr)`, `pack/textures/overrides/204telc__dan_flwr (albedo only, missing normal+mr)`, `pack/textures/overrides/204telc__dan_grss (albedo only, missing normal+mr)`, `pack/textures/overrides/204telc__dan_nelp (albedo only, missing normal+mr)`, `pack/textures/overrides/204telc__grass (albedo only, missing normal+mr)`, `pack/textures/overrides/207tel_1__nar_bar1 (albedo only, missing normal+mr)`, `pack/textures/overrides/207tel_1__nar_bar2 (albedo only, missing normal+mr)`, `pack/textures/overrides/207tel_1__nar_bar3 (albedo only, missing normal+mr)`, `pack/textures/overrides/207tel_1__nar_met1 (albedo only, missing normal+mr)`, `pack/textures/overrides/220telf__dan_flwr (albedo only, missing normal+mr)`, `pack/textures/overrides/220telf__dan_grss (albedo only, missing normal+mr)`, `pack/textures/overrides/220telf__dan_nelp (albedo only, missing normal+mr)` (+166 more)

## 4. Complete Per-Asset Pass/Fail Table (202 GLBs)

| # | GLB | Tracked | Status | Mats (Chk/Exm) | Imgs (MaxPx) | Max Emissive (F / S) | Inv UV % | Findings |
|---:|---|---|---|---:|---:|---:|---:|---|
| 1 | `pr_261_snowscape.glb` | local | FAIL (C) | 1/3 | 10 (512) | 0.82 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1 |
| 2 | `pr_bm_stall.glb` | local | FAIL (B,C,D) | 5/4 | 22 (512) | 1.00 / 2.10 | 46.0% | EMISSIVE_BLOOM_VIOLATIONx5; INVERTED_UV_WINDINGx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 3 | `pr_cit_aegis4.glb` | git | FAIL (C) | 4/1 | 16 (512) | 1.00 / 1.45 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; FLAT_MR_MAP[W]x1; FLAT_NORMAL_MAP[W]x1 |
| 4 | `pr_cit_cx9.glb` | git | FAIL (C) | 4/2 | 19 (512) | 1.00 / 1.55 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1 |
| 5 | `pr_cit_mod063.glb` | git | FAIL (C) | 6/3 | 31 (512) | 1.00 / 1.25 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx4; FLAT_MR_MAP[W]x1; FLAT_NORMAL_MAP[W]x2 |
| 6 | `pr_cit_mod099.glb` | git | FAIL (C) | 8/2 | 34 (512) | 1.00 / 1.25 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx4; FLAT_MR_MAP[W]x2; FLAT_NORMAL_MAP[W]x4 |
| 7 | `pr_cit_mod118.glb` | git | FAIL (C) | 4/6 | 35 (512) | 1.00 / 1.25 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx5; FLAT_NORMAL_MAP[W]x1 |
| 8 | `pr_cit_mod132.glb` | git | FAIL (C) | 4/4 | 28 (512) | 1.00 / 1.25 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx4; FLAT_NORMAL_MAP[W]x1 |
| 9 | `pr_cit_ts40.glb` | git | FAIL (C) | 3/2 | 16 (512) | 1.00 / 1.35 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1 |
| 10 | `pr_cit_verdant7.glb` | git | FAIL (C) | 4/1 | 16 (512) | 1.00 / 1.45 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; FLAT_MR_MAP[W]x1; FLAT_NORMAL_MAP[W]x1 |
| 11 | `pr_cit_viperk.glb` | git | FAIL (C) | 3/2 | 16 (512) | 1.00 / 1.30 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1 |
| 12 | `pr_cit_yard.glb` | git | FAIL (C) | 7/3 | 34 (512) | 1.00 / 1.25 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx4; FLAT_MR_MAP[W]x1; FLAT_NORMAL_MAP[W]x3 |
| 13 | `pr_cz_bowing_statue.glb` | local | WARN | 3/0 | 9 (512) | 0.00 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x1 |
| 14 | `pr_cz_cubicle_farm.glb` | local | FAIL (B,C) | 11/3 | 27 (2048) | 0.92 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx3; FLAT_NORMAL_MAP[W]x4; MISSING_MR_TEXTUREx6; MISSING_NM_TEXTUREx6; OVERSIZED_PROP_TEXTURE[W]x2 |
| 15 | `pr_cz_lorso_office.glb` | local | FAIL (B,C,D) | 11/3 | 35 (1536) | 0.95 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx3; FLAT_MR_MAP[W]x1; FLAT_NORMAL_MAP[W]x2; MISSING_MR_TEXTUREx2; MISSING_NM_TEXTUREx2; NON_POT_TEXTUREx3 |
| 16 | `pr_cz_mainframe_datacenter.glb` | local | FAIL (C) | 4/5 | 22 (2048) | 0.95 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx5; FLAT_NORMAL_MAP[W]x2; OVERSIZED_PROP_TEXTURE[W]x2 |
| 17 | `pr_dan_enclave_colonnade.glb` | git | PASS | 5/0 | 15 (512) | 0.00 / 1.00 | 0.0% | clean |
| 18 | `pr_dan_field_shrine.glb` | git | PASS | 4/0 | 12 (512) | 0.00 / 1.00 | 0.0% | clean |
| 19 | `pr_dan_khoonda_relay.glb` | git | WARN | 5/1 | 17 (512) | 0.70 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x1 |
| 20 | `pr_dist_rift.glb` | local | FAIL (B,C,D) | 3/2 | 9 (512) | 1.00 / 2.15 | 35.9% | EMISSIVE_BLOOM_VIOLATIONx3; INVERTED_UV_WINDINGx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1; NON_POT_TEXTUREx1 |
| 21 | `pr_dxn_mando_beacon.glb` | git | PASS | 4/1 | 16 (512) | 0.68 / 1.00 | 0.0% | clean |
| 22 | `pr_dxn_sith_obelisk.glb` | git | PASS | 3/1 | 13 (512) | 0.64 / 1.00 | 0.0% | clean |
| 23 | `pr_dxn_supply_cache.glb` | git | PASS | 6/1 | 22 (512) | 0.68 / 1.00 | 0.0% | clean |
| 24 | `pr_ebo_holo_proj.glb` | git | PASS | 0/9 | 31 (512) | 0.72 / 1.00 | 0.0% | clean |
| 25 | `pr_ebon_cockpit_hull.glb` | local | FAIL (C) | 5/3 | 18 (1024) | 1.00 / 1.65 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx3; FLAT_NORMAL_MAP[W]x1 |
| 26 | `pr_ebon_cockpit_seats.glb` | local | FAIL (C) | 5/2 | 17 (512) | 1.00 / 1.65 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx2; FLAT_NORMAL_MAP[W]x1 |
| 27 | `pr_ebon_exterior.glb` | git | FAIL (B) | 5/7 | 13 (2048) | 0.74 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 28 | `pr_ebon_lounge_seats.glb` | local | WARN | 5/0 | 15 (512) | 0.00 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x1 |
| 29 | `pr_ebon_nav_seats.glb` | local | FAIL (C) | 5/2 | 17 (512) | 1.00 / 1.65 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx2; FLAT_NORMAL_MAP[W]x1 |
| 30 | `pr_ebon_sec_comp.glb` | local | FAIL (B,C) | 4/4 | 14 (1024) | 1.00 / 1.65 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx5; FLAT_NORMAL_MAP[W]x1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 31 | `pr_emp_sovereign_dais.glb` | git | PASS | 4/1 | 17 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 32 | `pr_emp_threshold_arch.glb` | git | PASS | 4/1 | 17 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 33 | `pr_emp_throne.glb` | local | FAIL (C,D) | 4/2 | 21 (128) | 1.00 / 1.95 | 50.0% | EMISSIVE_BLOOM_VIOLATIONx3; FLAT_MR_MAP[W]x1; INVERTED_UV_WINDINGx1 |
| 34 | `pr_env_bed_cot.glb` | local | FAIL (C,D) | 5/1 | 17 (512) | 1.00 / 1.60 | 50.1% | EMISSIVE_BLOOM_VIOLATIONx1; INVERTED_UV_WINDINGx1; NON_POT_TEXTUREx3 |
| 35 | `pr_env_bench.glb` | local | FAIL (D) | 4/0 | 12 (512) | 0.00 / 1.00 | 50.0% | INVERTED_UV_WINDINGx1 |
| 36 | `pr_env_cantina_mug.glb` | local | FAIL (B,D) | 3/0 | 7 (512) | 0.00 / 1.00 | 14.6% | INVERTED_UV_WINDINGx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 37 | `pr_env_cantina_tbl.glb` | local | FAIL (D) | 4/0 | 12 (512) | 0.00 / 1.00 | 8.9% | INVERTED_UV_WINDINGx1 |
| 38 | `pr_env_chair_cantina.glb` | local | FAIL (D) | 4/0 | 12 (512) | 0.00 / 1.00 | 34.1% | INVERTED_UV_WINDINGx1 |
| 39 | `pr_env_chair_exec.glb` | local | FAIL (D) | 4/0 | 12 (512) | 0.00 / 1.00 | 48.6% | INVERTED_UV_WINDINGx1 |
| 40 | `pr_env_comm_panel.glb` | local | FAIL (C,D) | 4/3 | 18 (512) | 1.00 / 1.65 | 49.9% | EMISSIVE_BLOOM_VIOLATIONx3; INVERTED_UV_WINDINGx1 |
| 41 | `pr_env_comp_pnl.glb` | local | FAIL (C,D) | 4/3 | 18 (1536) | 1.00 / 1.65 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx3; NON_POT_TEXTUREx2; OVERSIZED_PROP_TEXTURE[W]x2 |
| 42 | `pr_env_crate.glb` | local | FAIL (C,D) | 5/1 | 17 (512) | 1.00 / 1.60 | 50.7% | EMISSIVE_BLOOM_VIOLATIONx1; INVERTED_UV_WINDINGx1; NON_POT_TEXTUREx3 |
| 43 | `pr_env_ex_desk.glb` | local | FAIL (C,D) | 4/2 | 16 (512) | 1.00 / 1.65 | 49.9% | EMISSIVE_BLOOM_VIOLATIONx2; INVERTED_UV_WINDINGx1 |
| 44 | `pr_env_file_cabinet.glb` | local | FAIL (C,D) | 4/1 | 14 (512) | 1.00 / 1.65 | 50.2% | EMISSIVE_BLOOM_VIOLATIONx1; INVERTED_UV_WINDINGx1; NON_POT_TEXTUREx3 |
| 45 | `pr_env_fuel_barrel.glb` | local | FAIL (C,D) | 5/1 | 17 (512) | 1.00 / 1.60 | 24.4% | EMISSIVE_BLOOM_VIOLATIONx1; INVERTED_UV_WINDINGx1; NON_POT_TEXTUREx3 |
| 46 | `pr_env_gen_table.glb` | local | FAIL (D) | 3/0 | 9 (512) | 0.00 / 1.00 | 50.0% | INVERTED_UV_WINDINGx1 |
| 47 | `pr_env_info_terminal.glb` | local | FAIL (C,D) | 3/2 | 13 (512) | 1.00 / 1.65 | 39.9% | EMISSIVE_BLOOM_VIOLATIONx2; INVERTED_UV_WINDINGx1 |
| 48 | `pr_env_kolto.glb` | local | FAIL (C,D) | 5/5 | 22 (512) | 1.00 / 1.65 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx4; NON_POT_TEXTUREx4 |
| 49 | `pr_env_kolto_tank.glb` | local | FAIL (C,D) | 6/5 | 25 (512) | 1.00 / 1.65 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx4; NON_POT_TEXTUREx7 |
| 50 | `pr_env_lab_bench.glb` | local | FAIL (C,D) | 4/1 | 14 (512) | 1.00 / 1.65 | 50.0% | EMISSIVE_BLOOM_VIOLATIONx1; INVERTED_UV_WINDINGx1 |
| 51 | `pr_env_lab_station.glb` | local | FAIL (C,D) | 5/5 | 22 (512) | 1.00 / 1.65 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx4; NON_POT_TEXTUREx7 |
| 52 | `pr_env_locker.glb` | local | FAIL (C,D) | 5/2 | 19 (512) | 1.00 / 1.65 | 49.8% | EMISSIVE_BLOOM_VIOLATIONx2; INVERTED_UV_WINDINGx1; NON_POT_TEXTUREx3 |
| 53 | `pr_env_locker_tall.glb` | local | FAIL (C,D) | 4/1 | 14 (512) | 1.00 / 1.65 | 50.7% | EMISSIVE_BLOOM_VIOLATIONx1; INVERTED_UV_WINDINGx1; NON_POT_TEXTUREx3 |
| 54 | `pr_env_med_canister.glb` | local | FAIL (C,D) | 4/1 | 14 (512) | 1.00 / 1.65 | 10.0% | EMISSIVE_BLOOM_VIOLATIONx1; INVERTED_UV_WINDINGx1; NON_POT_TEXTUREx3 |
| 55 | `pr_env_metal_case.glb` | local | FAIL (C,D) | 4/1 | 14 (512) | 1.00 / 1.65 | 50.0% | EMISSIVE_BLOOM_VIOLATIONx1; INVERTED_UV_WINDINGx1 |
| 56 | `pr_env_metal_crate.glb` | local | FAIL (C,D) | 4/1 | 14 (512) | 1.00 / 1.60 | 49.4% | EMISSIVE_BLOOM_VIOLATIONx1; INVERTED_UV_WINDINGx1 |
| 57 | `pr_env_nil_locker.glb` | local | FAIL (C,D) | 3/1 | 11 (512) | 1.00 / 1.55 | 50.2% | EMISSIVE_BLOOM_VIOLATIONx1; INVERTED_UV_WINDINGx1 |
| 58 | `pr_env_office_desk.glb` | local | FAIL (C,D) | 4/1 | 14 (512) | 1.00 / 1.65 | 51.2% | EMISSIVE_BLOOM_VIOLATIONx1; INVERTED_UV_WINDINGx1 |
| 59 | `pr_env_pazaak_deck.glb` | local | PASS | 5/0 | 15 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 60 | `pr_env_plasteel_cyl.glb` | local | FAIL (C,D) | 5/2 | 19 (512) | 1.00 / 1.65 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx2; NON_POT_TEXTUREx3 |
| 61 | `pr_env_pwr_conduit.glb` | local | FAIL (C,D) | 4/2 | 16 (512) | 1.00 / 1.65 | 13.4% | EMISSIVE_BLOOM_VIOLATIONx2; INVERTED_UV_WINDINGx1 |
| 62 | `pr_env_shelf_rack.glb` | local | FAIL (D) | 6/0 | 18 (512) | 0.00 / 1.00 | 42.3% | INVERTED_UV_WINDINGx1; NON_POT_TEXTUREx9 |
| 63 | `pr_env_sith_casket.glb` | local | FAIL (C,D) | 2/1 | 8 (512) | 1.00 / 1.35 | 48.8% | EMISSIVE_BLOOM_VIOLATIONx1; INVERTED_UV_WINDINGx1 |
| 64 | `pr_env_sith_monument.glb` | local | FAIL (C,D) | 2/1 | 8 (512) | 1.00 / 1.35 | 49.7% | EMISSIVE_BLOOM_VIOLATIONx1; INVERTED_UV_WINDINGx1 |
| 65 | `pr_env_sith_obelisk.glb` | local | FAIL (C,D) | 2/1 | 8 (512) | 1.00 / 1.35 | 49.6% | EMISSIVE_BLOOM_VIOLATIONx1; INVERTED_UV_WINDINGx1 |
| 66 | `pr_env_tomb_amphora.glb` | local | FAIL (D) | 3/0 | 9 (512) | 0.00 / 1.00 | 6.7% | INVERTED_UV_WINDINGx1 |
| 67 | `pr_env_tomb_urn.glb` | local | FAIL (D) | 3/0 | 9 (512) | 0.00 / 1.00 | 6.9% | INVERTED_UV_WINDINGx1 |
| 68 | `pr_env_workbench.glb` | local | FAIL (C,D) | 5/2 | 18 (512) | 1.00 / 1.70 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx2; NON_POT_TEXTUREx4 |
| 69 | `pr_exc_cargo_bay.glb` | local | FAIL (A,B,C) | 6/4 | 6 (512) | 0.96 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx5; MISSING_BC_TEXTUREx1; MISSING_MR_TEXTUREx6; MISSING_NM_TEXTUREx6 |
| 70 | `pr_flight_deck.glb` | local | FAIL (C,D) | 5/0 | 17 (128) | 1.00 / 1.30 | 50.0% | EMISSIVE_BLOOM_VIOLATIONx2; FLAT_MR_MAP[W]x2; INVERTED_UV_WINDINGx1 |
| 71 | `pr_furnace_boss.glb` | local | FAIL (C,D) | 7/2 | 31 (1024) | 1.00 / 3.20 | 50.1% | EMISSIVE_BLOOM_VIOLATIONx4; INVERTED_UV_WINDINGx1 |
| 72 | `pr_gh_clone_pod.glb` | local | FAIL (B,C,D) | 6/2 | 20 (512) | 1.00 / 2.30 | 25.3% | EMISSIVE_BLOOM_VIOLATIONx5; INVERTED_UV_WINDINGx1; MISSING_MR_TEXTUREx3; MISSING_NM_TEXTUREx2 |
| 73 | `pr_har_hull_rib.glb` | git | PASS | 4/1 | 15 (512) | 0.72 / 1.00 | 0.0% | clean |
| 74 | `pr_holonet_kiosk.glb` | local | FAIL (C,D) | 3/3 | 15 (512) | 1.00 / 2.60 | 22.4% | EMISSIVE_BLOOM_VIOLATIONx3; INVERTED_UV_WINDINGx1 |
| 75 | `pr_kor_salvage_rig.glb` | git | WARN | 5/1 | 17 (512) | 0.72 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x1 |
| 76 | `pr_kor_sith_obelisk.glb` | git | PASS | 3/1 | 13 (512) | 0.70 / 1.00 | 0.0% | clean |
| 77 | `pr_kor_tomb_brazier.glb` | git | WARN | 4/1 | 15 (512) | 0.70 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1 |
| 78 | `pr_mal_shadow_pylon.glb` | git | WARN | 5/0 | 17 (1024) | 0.72 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1 |
| 79 | `pr_mal_storm_brazier.glb` | git | PASS | 3/1 | 13 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 80 | `pr_mal_trayus_spire.glb` | git | WARN | 4/0 | 13 (1024) | 0.72 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1 |
| 81 | `pr_nar_bounty_kiosk.glb` | local | FAIL (C,D) | 3/4 | 17 (512) | 1.00 / 1.65 | 27.7% | EMISSIVE_BLOOM_VIOLATIONx4; INVERTED_UV_WINDINGx1 |
| 82 | `pr_nar_bz_arch.glb` | local | FAIL (C,D) | 3/5 | 19 (512) | 1.00 / 2.00 | 49.9% | EMISSIVE_BLOOM_VIOLATIONx5; INVERTED_UV_WINDINGx1 |
| 83 | `pr_nar_bz_crates.glb` | local | FAIL (B,C,D) | 7/2 | 24 (512) | 1.00 / 2.00 | 49.2% | EMISSIVE_BLOOM_VIOLATIONx3; INVERTED_UV_WINDINGx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 84 | `pr_nar_cable_arch.glb` | local | FAIL (C,D) | 4/2 | 16 (512) | 1.00 / 1.65 | 41.0% | EMISSIVE_BLOOM_VIOLATIONx2; INVERTED_UV_WINDINGx1 |
| 85 | `pr_nar_cargo_gantry.glb` | git | PASS | 3/2 | 17 (1024) | 0.74 / 1.00 | 0.0% | clean |
| 86 | `pr_nar_dock_crane.glb` | git | PASS | 3/2 | 17 (1024) | 0.74 / 1.00 | 0.0% | clean |
| 87 | `pr_nar_holo_billboard.glb` | local | FAIL (C,D) | 3/3 | 15 (512) | 1.00 / 2.10 | 50.0% | EMISSIVE_BLOOM_VIOLATIONx3; INVERTED_UV_WINDINGx1 |
| 88 | `pr_nar_hutt_holopylon.glb` | git | PASS | 4/2 | 21 (1024) | 0.74 / 1.00 | 0.0% | clean |
| 89 | `pr_nar_neon_marquee.glb` | local | FAIL (C,D) | 4/3 | 18 (512) | 1.00 / 1.65 | 49.9% | EMISSIVE_BLOOM_VIOLATIONx3; INVERTED_UV_WINDINGx1 |
| 90 | `pr_nar_neon_pillar.glb` | local | FAIL (C,D) | 3/3 | 15 (512) | 1.00 / 1.65 | 42.1% | EMISSIVE_BLOOM_VIOLATIONx3; INVERTED_UV_WINDINGx1 |
| 91 | `pr_nar_reclaimed_stall.glb` | local | FAIL (C,D) | 6/2 | 22 (512) | 1.00 / 1.65 | 32.1% | EMISSIVE_BLOOM_VIOLATIONx2; INVERTED_UV_WINDINGx1 |
| 92 | `pr_nar_refugee_barricade.glb` | git | PASS | 4/1 | 16 (1024) | 0.74 / 1.00 | 0.0% | clean |
| 93 | `pr_nar_refugee_canopy.glb` | git | PASS | 4/1 | 16 (1024) | 0.74 / 1.00 | 0.0% | clean |
| 94 | `pr_nar_shanty_awning.glb` | local | FAIL (C,D) | 6/1 | 20 (256) | 1.00 / 1.65 | 47.8% | EMISSIVE_BLOOM_VIOLATIONx1; INVERTED_UV_WINDINGx1 |
| 95 | `pr_nar_sky_megatower.glb` | git | PASS | 3/3 | 22 (1024) | 0.74 / 1.00 | 0.0% | clean |
| 96 | `pr_nar_speeder.glb` | local | FAIL (C,D) | 3/4 | 17 (256) | 1.00 / 2.10 | 41.1% | EMISSIVE_BLOOM_VIOLATIONx3; INVERTED_UV_WINDINGx1 |
| 97 | `pr_nar_stall_arm.glb` | local | FAIL (C,D) | 4/4 | 20 (512) | 1.00 / 2.00 | 47.4% | EMISSIVE_BLOOM_VIOLATIONx4; INVERTED_UV_WINDINGx1 |
| 98 | `pr_nar_stall_sp.glb` | local | FAIL (B,C,D) | 7/2 | 22 (512) | 1.00 / 2.00 | 45.2% | EMISSIVE_BLOOM_VIOLATIONx5; INVERTED_UV_WINDINGx1; MISSING_MR_TEXTUREx3; MISSING_NM_TEXTUREx3 |
| 99 | `pr_nar_vent_stack.glb` | local | FAIL (C,D) | 4/3 | 18 (256) | 1.00 / 1.65 | 30.4% | EMISSIVE_BLOOM_VIOLATIONx2; INVERTED_UV_WINDINGx1 |
| 100 | `pr_npc_brianna.glb` | git | FAIL (B) | 8/0 | 21 (1024) | 0.00 / 1.00 | 0.0% | FLAT_MR_MAP[W]x2; MISSING_NM_TEXTUREx3 |
| 101 | `pr_npc_meilin_korr.glb` | git | FAIL (B) | 7/1 | 18 (1024) | 0.28 / 1.00 | 0.0% | FLAT_MR_MAP[W]x2; MISSING_NM_TEXTUREx3 |
| 102 | `pr_npc_mikal.glb` | git | FAIL (B) | 7/0 | 18 (1024) | 0.00 / 1.00 | 0.0% | FLAT_MR_MAP[W]x2; MISSING_NM_TEXTUREx3 |
| 103 | `pr_ond_bazaar_canopy.glb` | git | PASS | 5/1 | 19 (512) | 0.70 / 1.00 | 0.0% | clean |
| 104 | `pr_ond_diplomat.glb` | local | PASS | 2/0 | 6 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 105 | `pr_ond_iziz_barricade.glb` | git | WARN | 4/2 | 19 (512) | 0.70 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x1 |
| 106 | `pr_ond_plaza_lantern.glb` | git | PASS | 3/1 | 13 (512) | 0.70 / 1.00 | 0.0% | clean |
| 107 | `pr_ond_stage.glb` | local | FAIL (B,C,D) | 6/4 | 23 (512) | 1.00 / 2.70 | 18.9% | EMISSIVE_BLOOM_VIOLATIONx6; FLAT_NORMAL_MAP[W]x1; INVERTED_UV_WINDINGx1; MISSING_MR_TEXTUREx3; MISSING_NM_TEXTUREx2 |
| 108 | `pr_per_asteroid_drift.glb` | git | PASS | 4/1 | 16 (512) | 0.73 / 1.00 | 0.0% | clean |
| 109 | `pr_per_fuel_manifold.glb` | git | PASS | 4/1 | 16 (512) | 0.74 / 1.00 | 0.0% | clean |
| 110 | `pr_per_kolto_stasis.glb` | git | PASS | 3/3 | 19 (512) | 0.72 / 1.00 | 0.0% | clean |
| 111 | `pr_pir_beacon.glb` | local | FAIL (B,C,D) | 4/2 | 15 (512) | 1.00 / 2.80 | 20.8% | EMISSIVE_BLOOM_VIOLATIONx3; INVERTED_UV_WINDINGx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 112 | `pr_pit_pylon.glb` | local | FAIL (C,D) | 3/3 | 15 (512) | 1.00 / 2.70 | 35.0% | EMISSIVE_BLOOM_VIOLATIONx3; INVERTED_UV_WINDINGx1 |
| 113 | `pr_ring_door.glb` | local | FAIL (A,B,C) | 6/1 | 4 (512) | 1.00 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx2; MISSING_BC_TEXTUREx2; MISSING_MR_TEXTUREx6; MISSING_NM_TEXTUREx6 |
| 114 | `pr_ring_screen.glb` | local | FAIL (C) | 0/4 | 2 (512) | 1.00 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx2 |
| 115 | `pr_sera_vane.glb` | local | FAIL (D) | 5/0 | 15 (1024) | 0.00 / 1.00 | 19.3% | FLAT_NORMAL_MAP[W]x1; INVERTED_UV_WINDINGx1 |
| 116 | `pr_swoop_paddock.glb` | local | FAIL (A,B,C) | 8/2 | 14 (2048) | 0.75 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; FLAT_NORMAL_MAP[W]x1; MISSING_BC_TEXTUREx4; MISSING_MR_TEXTUREx4; MISSING_NM_TEXTUREx4 |
| 117 | `pr_swp_monitor.glb` | local | FAIL (A,B,C,D) | 3/4 | 7 (1024) | 0.78 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_BC_TEXTUREx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1; NON_POT_TEXTUREx1 |
| 118 | `pr_tact_holo.glb` | local | FAIL (B,C,D) | 3/2 | 12 (512) | 1.00 / 2.90 | 11.2% | EMISSIVE_BLOOM_VIOLATIONx3; FLAT_NORMAL_MAP[W]x1; INVERTED_UV_WINDINGx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 119 | `pr_tel_acad_court_rib.glb` | git | PASS | 4/1 | 14 (1024) | 0.62 / 1.00 | 0.0% | clean |
| 120 | `pr_tel_acad_holocron_jedi.glb` | git | PASS | 4/1 | 14 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 121 | `pr_tel_acad_holocron_sith.glb` | git | FAIL (C) | 4/1 | 14 (1024) | 0.76 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1 |
| 122 | `pr_tel_acad_ice_column.glb` | git | PASS | 4/1 | 14 (1024) | 0.62 / 1.00 | 0.0% | clean |
| 123 | `pr_tel_acad_marble_rib.glb` | git | PASS | 4/1 | 14 (1024) | 0.62 / 1.00 | 0.0% | clean |
| 124 | `pr_tel_alien_planter_low.glb` | local | FAIL (B) | 7/0 | 20 (512) | 0.55 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 125 | `pr_tel_alien_planter_tall.glb` | local | FAIL (B) | 6/0 | 17 (512) | 0.50 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 126 | `pr_tel_ascent_sky.glb` | git | WARN | 1/0 | 4 (1024) | 0.72 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1; FLAT_NORMAL_MAP[W]x1 |
| 127 | `pr_tel_atrium_tree_a.glb` | local | PASS | 3/0 | 9 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 128 | `pr_tel_atrium_tree_b.glb` | local | PASS | 3/0 | 9 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 129 | `pr_tel_bachaani.glb` | local | FAIL (B,C) | 9/3 | 33 (1024) | 0.76 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; FLAT_MR_MAP[W]x1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 130 | `pr_tel_cantina_bar_hw.glb` | local | FAIL (C) | 8/1 | 29 (512) | 1.00 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx3; FLAT_MR_MAP[W]x2 |
| 131 | `pr_tel_cantina_barware.glb` | local | PASS | 4/5 | 27 (512) | 0.00 / 1.00 | 0.0% | clean |
| 132 | `pr_tel_cantina_tableware.glb` | local | PASS | 4/5 | 27 (512) | 0.00 / 1.00 | 0.0% | clean |
| 133 | `pr_tel_comm_console.glb` | local | FAIL (B,C) | 3/2 | 12 (1024) | 0.80 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx2; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 134 | `pr_tel_czerka_sign.glb` | local | FAIL (B,C) | 3/0 | 8 (1024) | 1.00 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 135 | `pr_tel_double_bed.glb` | local | FAIL (C) | 6/1 | 20 (1024) | 1.00 / 1.05 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1 |
| 136 | `pr_tel_dxun_bed1.glb` | local | PASS | 5/0 | 15 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 137 | `pr_tel_dxun_bed2.glb` | local | PASS | 5/0 | 15 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 138 | `pr_tel_dxun_bed3.glb` | local | PASS | 5/0 | 15 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 139 | `pr_tel_dxun_bed4.glb` | local | PASS | 5/0 | 15 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 140 | `pr_tel_dxun_bed_west.glb` | local | PASS | 5/0 | 15 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 141 | `pr_tel_force_cage.glb` | local | FAIL (B) | 5/1 | 15 (512) | 0.68 / 1.00 | 0.0% | MISSING_MR_TEXTUREx2; MISSING_NM_TEXTUREx2 |
| 142 | `pr_tel_force_cage_bare.glb` | local | FAIL (B) | 3/1 | 9 (512) | 0.68 / 1.00 | 0.0% | MISSING_MR_TEXTUREx2; MISSING_NM_TEXTUREx2 |
| 143 | `pr_tel_fountain.glb` | local | PASS | 7/5 | 29 (512) | 0.65 / 1.00 | 0.0% | clean |
| 144 | `pr_tel_ith_bookcase.glb` | local | FAIL (B,C) | 4/3 | 17 (1024) | 1.00 / 1.05 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx2; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 145 | `pr_tel_ith_chodo_sanctuary.glb` | local | FAIL (B,C) | 12/0 | 36 (1024) | 1.00 / 1.15 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; FLAT_NORMAL_MAP[W]x2; MISSING_NM_TEXTUREx1 |
| 146 | `pr_tel_ith_court_gardens.glb` | local | FAIL (B,C) | 12/0 | 36 (1024) | 1.00 / 1.15 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; FLAT_NORMAL_MAP[W]x2; MISSING_NM_TEXTUREx1 |
| 147 | `pr_tel_ith_lights_court.glb` | local | PASS | 0/3 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 148 | `pr_tel_ith_lights_rec.glb` | local | PASS | 0/3 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 149 | `pr_tel_ith_reception_garden.glb` | local | FAIL (B,C) | 12/0 | 36 (1024) | 1.00 / 1.15 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; FLAT_NORMAL_MAP[W]x2; MISSING_NM_TEXTUREx1 |
| 150 | `pr_tel_ith_vivarium_flora.glb` | local | FAIL (B) | 5/0 | 14 (512) | 0.55 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 151 | `pr_tel_ith_vivarium_lab.glb` | local | FAIL (B,C) | 11/0 | 33 (1024) | 1.00 / 1.15 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; FLAT_NORMAL_MAP[W]x2; MISSING_NM_TEXTUREx1 |
| 152 | `pr_tel_marble_fountain.glb` | local | PASS | 7/4 | 27 (512) | 0.65 / 1.00 | 0.0% | clean |
| 153 | `pr_tel_planter_large.glb` | local | FAIL (C) | 9/1 | 29 (1024) | 0.76 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; FLAT_MR_MAP[W]x1 |
| 154 | `pr_tel_polar_door.glb` | git | FAIL (C) | 6/1 | 20 (1024) | 0.82 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1 |
| 155 | `pr_tel_polar_glacier_crag.glb` | git | PASS | 3/0 | 9 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 156 | `pr_tel_potted_plant.glb` | local | FAIL (B) | 8/0 | 23 (512) | 0.55 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 157 | `pr_tel_potted_urn.glb` | local | FAIL (B) | 7/0 | 20 (512) | 0.50 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 158 | `pr_tel_reception_desk.glb` | local | FAIL (C) | 2/2 | 10 (1024) | 0.76 / 1.00 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1 |
| 159 | `pr_tel_ring_room.glb` | local | PASS | 6/3 | 24 (1024) | 0.64 / 1.00 | 0.0% | clean |
| 160 | `pr_tel_surf_chaos_waste.glb` | git | PASS | 2/0 | 6 (1024) | 0.58 / 1.00 | 0.0% | clean |
| 161 | `pr_tel_surf_cliff_buttress_03.glb` | git | PASS | 3/0 | 9 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 162 | `pr_tel_surf_cliff_crag_01.glb` | git | PASS | 2/0 | 6 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 163 | `pr_tel_surf_cliff_spire_02.glb` | git | PASS | 2/0 | 6 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 164 | `pr_tel_surf_fern_01.glb` | git | PASS | 4/0 | 12 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 165 | `pr_tel_surf_shield_curtain.glb` | git | PASS | 0/2 | 2 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 166 | `pr_tel_surf_shield_pylon.glb` | git | PASS | 4/2 | 14 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 167 | `pr_tel_surf_shield_ray.glb` | git | PASS | 0/4 | 4 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 168 | `pr_tel_surf_swoop.glb` | git | FAIL (C) | 7/4 | 34 (1024) | 1.00 / 1.65 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx4 |
| 169 | `pr_tel_surf_tree_01.glb` | git | PASS | 3/0 | 9 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 170 | `pr_tel_surf_tree_02.glb` | git | PASS | 3/0 | 9 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 171 | `pr_tel_surf_tree_03.glb` | git | PASS | 3/0 | 9 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 172 | `pr_tel_surf_wildflower_01.glb` | git | PASS | 4/0 | 12 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 173 | `pr_tsf_arch_glb.glb` | git | FAIL (C) | 3/2 | 17 (512) | 1.00 / 1.35 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx2; FLAT_MR_MAP[W]x1; FLAT_NORMAL_MAP[W]x2 |
| 174 | `pr_tsf_wing_glb.glb` | git | FAIL (C) | 5/4 | 30 (512) | 1.00 / 1.35 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx3; FLAT_MR_MAP[W]x1; FLAT_NORMAL_MAP[W]x4 |
| 175 | `pr_wpn_double_sword.glb` | local | PASS | 2/1 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 176 | `pr_wpn_forcepike.glb` | local | FAIL (B,C) | 5/1 | 14 (512) | 1.00 / 1.55 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx2; MISSING_MR_TEXTUREx2; MISSING_NM_TEXTUREx2 |
| 177 | `pr_wpn_gaffi.glb` | local | PASS | 2/1 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 178 | `pr_wpn_longsword.glb` | local | PASS | 2/1 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 179 | `pr_wpn_longsword_ornate.glb` | local | PASS | 2/1 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 180 | `pr_wpn_plasma_torch.glb` | local | FAIL (C) | 4/1 | 13 (256) | 1.00 / 1.75 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1 |
| 181 | `pr_wpn_qtrstaff.glb` | local | PASS | 2/1 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 182 | `pr_wpn_qtrstaff_electro.glb` | local | FAIL (B,C) | 3/1 | 10 (512) | 1.00 / 1.45 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 183 | `pr_wpn_shortsword.glb` | local | PASS | 2/1 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 184 | `pr_wpn_shortsword_ryyk.glb` | local | PASS | 2/1 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 185 | `pr_wpn_stunbaton.glb` | local | FAIL (B,C) | 5/0 | 11 (256) | 1.00 / 1.55 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx2; MISSING_MR_TEXTUREx2; MISSING_NM_TEXTUREx2 |
| 186 | `pr_wpn_stunbaton_heavy.glb` | local | FAIL (B,C) | 5/0 | 11 (256) | 1.00 / 1.55 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx2; MISSING_MR_TEXTUREx2; MISSING_NM_TEXTUREx2 |
| 187 | `pr_wpn_vibro_double.glb` | local | FAIL (B,C) | 4/1 | 13 (512) | 1.00 / 1.45 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 188 | `pr_wpn_vibro_double_sith.glb` | local | FAIL (B,C) | 4/1 | 13 (512) | 1.00 / 1.45 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 189 | `pr_wpn_vibro_double_trand.glb` | local | FAIL (B,C) | 4/1 | 13 (512) | 1.00 / 1.45 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 190 | `pr_wpn_vibro_double_zhaboka.glb` | local | FAIL (B,C) | 4/1 | 13 (512) | 1.00 / 1.45 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 191 | `pr_wpn_vibroblade.glb` | local | FAIL (B,C) | 4/1 | 13 (512) | 1.00 / 1.45 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 192 | `pr_wpn_vibroblade_elite.glb` | local | FAIL (B,C) | 4/1 | 13 (512) | 1.00 / 1.45 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 193 | `pr_wpn_vibroblade_zabrak.glb` | local | FAIL (B,C) | 4/1 | 13 (512) | 1.00 / 1.45 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 194 | `pr_wpn_vibrocutter.glb` | local | FAIL (B,C) | 4/1 | 13 (512) | 1.00 / 1.45 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 195 | `pr_wpn_vibrosword.glb` | local | FAIL (B,C) | 4/1 | 13 (512) | 1.00 / 1.45 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 196 | `pr_wpn_vibrosword_ancient.glb` | local | FAIL (B,C) | 4/1 | 13 (512) | 1.00 / 1.40 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 197 | `pr_wpn_vibrosword_echani.glb` | local | FAIL (B,C) | 4/1 | 13 (512) | 1.00 / 1.45 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 198 | `pr_wpn_vibrosword_mando.glb` | local | FAIL (B,C) | 4/1 | 13 (512) | 1.00 / 1.45 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 199 | `pr_wpn_vibrosword_sith.glb` | local | FAIL (B,C) | 4/1 | 13 (512) | 1.00 / 1.45 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 200 | `pr_wpn_waraxe.glb` | local | PASS | 3/1 | 12 (512) | 0.00 / 1.00 | 0.0% | clean |
| 201 | `pr_wpn_waraxe_arggarok.glb` | local | FAIL (B,C) | 5/1 | 16 (512) | 1.00 / 1.45 | 0.0% | EMISSIVE_BLOOM_VIOLATIONx1; MISSING_MR_TEXTUREx1; MISSING_NM_TEXTUREx1 |
| 202 | `pr_wpn_warblade.glb` | local | PASS | 3/1 | 12 (512) | 0.00 / 1.00 | 0.0% | clean |
