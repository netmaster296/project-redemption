# Project Redemption -- Binary GLB & Custom Texture PBR Audit Report

- **Audited Repo Revision:** `3e14988` (`tools/qa/audit_pack_pbr.py`)
- **Total `pack/models/*.glb` Audited:** `242` (`216` git-tracked + `26` gitignored local pack models)
- **In-Flight Wave 7A / 7B Baseline:** Wave 7A (`wave7a-lanec-integrated` @ `38635e7`, 17 GLBs) and Wave 7B (`wave7b-lanec-integrated` @ `8c86cf0`, 20 GLBs) were independently pre-verified with **0 non-exempt PBR failures**, **0 emissive bloom violations**, and **100% POT embedded maps**.
- **Exemption Policy:** Collision/invisible volumes, translucent `BLEND` glass/canopies/forcefields/water/mist/beams/vials, and explicitly named small indicator LEDs/lights/screens/holos/signs are exempt from mandatory `BC + MR + NM` structural map checks (reported per asset in `Exempt`), while **ALL** materials (exempt and non-exempt) remain subject to Class C bloom-safe emissive limits (`emissiveFactor <= 0.74`, `KHR_materials_emissive_strength <= 1.0`).

## 1. Executive Summary

| Metric / Failure Class | Count | Share | Severity / Rule |
|---|---:|---:|---|
| Total GLBs Audited | 242 | 100.0% | `216` tracked / `26` local pack |
| Zero-Blocker Clean GLBs | 242 | 100.0% | `222` zero-issue + `20` warn-only |
| Flagged GLBs (Any BLOCKER) | 0 | 0.0% | Fails `--strict` gate |
| **Class A** (Missing `BC` / Flat Untextured Primary Material) | 0 | 0.0% | CRITICAL BLOCKER |
| **Class B** (Missing `MR` and/or `NM` on Primary Material) | 0 | 0.0% | HIGH BLOCKER (`+20` flat dummy map WARN) |
| **Class C** (Emissive Bloom: `emissiveFactor > 0.74` or `emissiveStrength > 1.0`) | 0 | 0.0% | BLOOM BLOCKER |
| **Class D** (UV Winding / Non-POT / Oversized / Corrupt) | 0 | 0.0% | HYGIENE BLOCKER (`0` inverted UV, `0` non-POT) |

## 2. Grouped Remediation Batches (Mapped to `tools/assets/build_*.py`)

All audited GLBs passed with zero blockers.

## 3. Custom Texture Directory Audit (`pack/textures/` & `assets/`)

| Tree | Total Files | Valid | Corrupt | Skyboxes | UI / Atlas / QA | PBR Surface Files | PBR Stems (Full BC+N+MR / BC+N / BC-only) | Non-POT PBR |
|---|---:|---:|---:|---:|---:|---:|---|---:|
| `pack/textures` | 230 | 230 | 0 | 14 | 5 | 211 | 8 / 6 / 175 (of 189) | 0 |
| `assets` | 0 | 0 | 0 | 0 | 0 | 0 | 0 / 0 / 0 (of 0) | 0 |

- **`pack/textures` Incomplete PBR Map Stems (181):** `pack/textures/overrides/203tell__dan_grss (albedo only, missing normal+mr)`, `pack/textures/overrides/203tell__grass (albedo only, missing normal+mr)`, `pack/textures/overrides/203tell__tel_flwr (albedo only, missing normal+mr)`, `pack/textures/overrides/203tell__tel_nelp (albedo only, missing normal+mr)`, `pack/textures/overrides/204telc__dan_flwr (albedo only, missing normal+mr)`, `pack/textures/overrides/204telc__dan_grss (albedo only, missing normal+mr)`, `pack/textures/overrides/204telc__dan_nelp (albedo only, missing normal+mr)`, `pack/textures/overrides/204telc__grass (albedo only, missing normal+mr)`, `pack/textures/overrides/207tel_1__nar_bar1 (albedo only, missing normal+mr)`, `pack/textures/overrides/207tel_1__nar_bar2 (albedo only, missing normal+mr)`, `pack/textures/overrides/207tel_1__nar_bar3 (albedo only, missing normal+mr)`, `pack/textures/overrides/207tel_1__nar_met1 (albedo only, missing normal+mr)`, `pack/textures/overrides/220telf__dan_flwr (albedo only, missing normal+mr)`, `pack/textures/overrides/220telf__dan_grss (albedo only, missing normal+mr)`, `pack/textures/overrides/220telf__dan_nelp (albedo only, missing normal+mr)` (+166 more)

## 4. Complete Per-Asset Pass/Fail Table (242 GLBs)

| # | GLB | Tracked | Status | Mats (Chk/Exm) | Imgs (MaxPx) | Max Emissive (F / S) | Inv UV % | Findings |
|---:|---|---|---|---:|---:|---:|---:|---|
| 1 | `pr_261_snowscape.glb` | git | PASS | 1/3 | 10 (512) | 0.72 / 1.00 | 0.0% | clean |
| 2 | `pr_bm_stall.glb` | git | PASS | 5/4 | 30 (512) | 0.72 / 1.00 | 0.0% | clean |
| 3 | `pr_cit_aegis4.glb` | git | WARN | 7/1 | 26 (1024) | 0.72 / 1.00 | 0.0% | FLAT_MR_MAP[W]x2; FLAT_NORMAL_MAP[W]x3 |
| 4 | `pr_cit_cx9.glb` | git | WARN | 6/2 | 25 (1024) | 0.72 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x1 |
| 5 | `pr_cit_mod063.glb` | git | PASS | 6/3 | 31 (512) | 0.72 / 1.00 | 0.0% | clean |
| 6 | `pr_cit_mod099.glb` | git | PASS | 7/3 | 34 (512) | 0.72 / 1.00 | 0.0% | clean |
| 7 | `pr_cit_mod118.glb` | git | PASS | 4/6 | 35 (512) | 0.72 / 1.00 | 0.0% | clean |
| 8 | `pr_cit_mod132.glb` | git | PASS | 4/4 | 28 (512) | 0.72 / 1.00 | 0.0% | clean |
| 9 | `pr_cit_ts40.glb` | git | WARN | 5/2 | 22 (1024) | 0.72 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x1 |
| 10 | `pr_cit_verdant7.glb` | git | WARN | 6/1 | 22 (1024) | 0.72 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1; FLAT_NORMAL_MAP[W]x2 |
| 11 | `pr_cit_viperk.glb` | git | WARN | 5/2 | 22 (1024) | 0.72 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x1 |
| 12 | `pr_cit_yard.glb` | git | WARN | 7/5 | 38 (1024) | 0.74 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x3 |
| 13 | `pr_cz_bowing_statue.glb` | local | WARN | 3/0 | 9 (512) | 0.00 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x1 |
| 14 | `pr_cz_cubicle_farm.glb` | git | PASS | 11/3 | 43 (1024) | 0.70 / 1.00 | 0.0% | clean |
| 15 | `pr_cz_lorso_office.glb` | git | PASS | 11/3 | 43 (1024) | 0.70 / 1.00 | 0.0% | clean |
| 16 | `pr_cz_mainframe_datacenter.glb` | git | PASS | 4/5 | 32 (1024) | 0.70 / 1.00 | 0.0% | clean |
| 17 | `pr_dan_enclave_colonnade.glb` | git | PASS | 5/0 | 15 (512) | 0.00 / 1.00 | 0.0% | clean |
| 18 | `pr_dan_field_shrine.glb` | git | PASS | 4/0 | 12 (512) | 0.00 / 1.00 | 0.0% | clean |
| 19 | `pr_dan_khoonda_relay.glb` | git | WARN | 5/1 | 17 (512) | 0.70 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x1 |
| 20 | `pr_dist_rift.glb` | git | PASS | 3/2 | 13 (512) | 0.72 / 1.00 | 0.0% | clean |
| 21 | `pr_dxn_mando_beacon.glb` | git | PASS | 4/1 | 16 (512) | 0.68 / 1.00 | 0.0% | clean |
| 22 | `pr_dxn_sith_obelisk.glb` | git | PASS | 3/1 | 13 (512) | 0.64 / 1.00 | 0.0% | clean |
| 23 | `pr_dxn_supply_cache.glb` | git | PASS | 6/1 | 22 (512) | 0.68 / 1.00 | 0.0% | clean |
| 24 | `pr_ebo_holo_proj.glb` | git | PASS | 0/9 | 31 (512) | 0.72 / 1.00 | 0.0% | clean |
| 25 | `pr_ebon_cockpit_hull.glb` | git | PASS | 5/3 | 24 (1024) | 0.70 / 1.00 | 0.0% | clean |
| 26 | `pr_ebon_cockpit_seats.glb` | git | PASS | 5/2 | 21 (512) | 0.70 / 1.00 | 0.0% | clean |
| 27 | `pr_ebon_exterior.glb` | git | PASS | 5/7 | 15 (2048) | 0.74 / 1.00 | 0.0% | clean |
| 28 | `pr_ebon_lounge_seats.glb` | local | WARN | 5/0 | 15 (512) | 0.00 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x1 |
| 29 | `pr_ebon_nav_seats.glb` | git | PASS | 5/2 | 21 (512) | 0.70 / 1.00 | 0.0% | clean |
| 30 | `pr_ebon_sec_comp.glb` | git | PASS | 4/4 | 24 (1024) | 0.70 / 1.00 | 0.0% | clean |
| 31 | `pr_emp_sovereign_dais.glb` | git | PASS | 4/1 | 17 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 32 | `pr_emp_threshold_arch.glb` | git | PASS | 4/1 | 17 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 33 | `pr_emp_throne.glb` | git | PASS | 4/2 | 21 (512) | 0.72 / 1.00 | 0.0% | clean |
| 34 | `pr_env_bed_cot.glb` | git | PASS | 5/1 | 17 (512) | 0.72 / 1.00 | 0.0% | clean |
| 35 | `pr_env_bench.glb` | git | PASS | 4/0 | 12 (512) | 0.00 / 1.00 | 0.0% | clean |
| 36 | `pr_env_cantina_mug.glb` | git | PASS | 3/0 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 37 | `pr_env_cantina_tbl.glb` | git | PASS | 4/0 | 12 (512) | 0.00 / 1.00 | 0.0% | clean |
| 38 | `pr_env_chair_cantina.glb` | git | PASS | 4/0 | 12 (512) | 0.00 / 1.00 | 0.0% | clean |
| 39 | `pr_env_chair_exec.glb` | git | PASS | 4/0 | 12 (512) | 0.00 / 1.00 | 0.0% | clean |
| 40 | `pr_env_comm_panel.glb` | git | PASS | 4/3 | 18 (512) | 0.72 / 1.00 | 0.0% | clean |
| 41 | `pr_env_comp_pnl.glb` | git | PASS | 4/3 | 18 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 42 | `pr_env_crate.glb` | git | PASS | 5/1 | 17 (512) | 0.72 / 1.00 | 0.0% | clean |
| 43 | `pr_env_ex_desk.glb` | git | PASS | 4/2 | 16 (512) | 0.72 / 1.00 | 0.0% | clean |
| 44 | `pr_env_file_cabinet.glb` | git | PASS | 4/1 | 14 (512) | 0.72 / 1.00 | 0.0% | clean |
| 45 | `pr_env_fuel_barrel.glb` | git | PASS | 5/1 | 17 (512) | 0.72 / 1.00 | 0.0% | clean |
| 46 | `pr_env_gen_table.glb` | git | PASS | 3/0 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 47 | `pr_env_info_terminal.glb` | git | PASS | 3/2 | 13 (512) | 0.72 / 1.00 | 0.0% | clean |
| 48 | `pr_env_kolto.glb` | git | PASS | 5/5 | 22 (512) | 0.72 / 1.00 | 0.0% | clean |
| 49 | `pr_env_kolto_tank.glb` | git | PASS | 6/5 | 25 (512) | 0.72 / 1.00 | 0.0% | clean |
| 50 | `pr_env_lab_bench.glb` | git | PASS | 4/1 | 14 (512) | 0.72 / 1.00 | 0.0% | clean |
| 51 | `pr_env_lab_station.glb` | git | PASS | 5/5 | 22 (512) | 0.72 / 1.00 | 0.0% | clean |
| 52 | `pr_env_locker.glb` | git | PASS | 5/2 | 19 (512) | 0.72 / 1.00 | 0.0% | clean |
| 53 | `pr_env_locker_tall.glb` | git | PASS | 4/1 | 14 (512) | 0.72 / 1.00 | 0.0% | clean |
| 54 | `pr_env_med_canister.glb` | git | PASS | 4/1 | 14 (512) | 0.72 / 1.00 | 0.0% | clean |
| 55 | `pr_env_metal_case.glb` | git | PASS | 4/1 | 14 (512) | 0.72 / 1.00 | 0.0% | clean |
| 56 | `pr_env_metal_crate.glb` | git | PASS | 4/1 | 14 (512) | 0.72 / 1.00 | 0.0% | clean |
| 57 | `pr_env_nil_locker.glb` | git | PASS | 3/1 | 11 (512) | 0.72 / 1.00 | 0.0% | clean |
| 58 | `pr_env_office_desk.glb` | git | PASS | 4/1 | 14 (512) | 0.72 / 1.00 | 0.0% | clean |
| 59 | `pr_env_pazaak_deck.glb` | local | PASS | 5/0 | 15 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 60 | `pr_env_plasteel_cyl.glb` | git | PASS | 5/2 | 19 (512) | 0.72 / 1.00 | 0.0% | clean |
| 61 | `pr_env_pwr_conduit.glb` | git | PASS | 4/2 | 16 (512) | 0.72 / 1.00 | 0.0% | clean |
| 62 | `pr_env_shelf_rack.glb` | git | PASS | 6/0 | 18 (512) | 0.00 / 1.00 | 0.0% | clean |
| 63 | `pr_env_sith_casket.glb` | git | PASS | 2/1 | 8 (512) | 0.70 / 1.00 | 0.0% | clean |
| 64 | `pr_env_sith_monument.glb` | git | PASS | 2/1 | 8 (512) | 0.70 / 1.00 | 0.0% | clean |
| 65 | `pr_env_sith_obelisk.glb` | git | PASS | 2/1 | 8 (512) | 0.70 / 1.00 | 0.0% | clean |
| 66 | `pr_env_tomb_amphora.glb` | git | PASS | 3/0 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 67 | `pr_env_tomb_urn.glb` | git | PASS | 3/0 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 68 | `pr_env_workbench.glb` | git | PASS | 5/2 | 18 (512) | 0.72 / 1.00 | 0.0% | clean |
| 69 | `pr_exc_cargo_bay.glb` | git | PASS | 6/4 | 30 (512) | 0.70 / 1.00 | 0.0% | clean |
| 70 | `pr_flight_deck.glb` | git | PASS | 5/0 | 17 (512) | 0.72 / 1.00 | 0.0% | clean |
| 71 | `pr_furnace_boss.glb` | git | PASS | 7/2 | 31 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 72 | `pr_gh_clone_pod.glb` | git | PASS | 6/2 | 29 (512) | 0.72 / 1.00 | 0.0% | clean |
| 73 | `pr_har152_vip_bed.glb` | git | PASS | 7/2 | 26 (512) | 0.70 / 1.00 | 0.0% | clean |
| 74 | `pr_har152_vip_holodesk.glb` | git | PASS | 7/2 | 25 (512) | 0.70 / 1.00 | 0.0% | clean |
| 75 | `pr_har152_vip_lounge.glb` | git | PASS | 6/3 | 23 (512) | 0.70 / 1.00 | 0.0% | clean |
| 76 | `pr_har152_vip_paneling.glb` | git | PASS | 5/1 | 18 (512) | 0.70 / 1.00 | 0.0% | clean |
| 77 | `pr_har153_catwalk_stanchion.glb` | git | PASS | 4/2 | 20 (512) | 0.65 / 1.00 | 0.0% | clean |
| 78 | `pr_har153_coolant_manifold.glb` | git | PASS | 4/3 | 21 (512) | 0.62 / 1.00 | 0.0% | clean |
| 79 | `pr_har153_ion_turbine.glb` | git | PASS | 5/2 | 23 (512) | 0.65 / 1.00 | 0.0% | clean |
| 80 | `pr_har153_relay_cabinet.glb` | git | PASS | 5/3 | 27 (512) | 0.65 / 1.00 | 0.0% | clean |
| 81 | `pr_har_ghost_coolant_haze.glb` | git | PASS | 2/1 | 8 (512) | 0.07 / 1.00 | 0.0% | clean |
| 82 | `pr_har_ghost_duty_station.glb` | git | PASS | 5/3 | 26 (512) | 0.66 / 1.00 | 0.0% | clean |
| 83 | `pr_har_ghost_emerg_panel.glb` | git | PASS | 5/2 | 23 (512) | 0.65 / 1.00 | 0.0% | clean |
| 84 | `pr_har_ghost_trooper_kit.glb` | git | PASS | 4/2 | 18 (512) | 0.00 / 1.00 | 0.0% | clean |
| 85 | `pr_har_hull_rib.glb` | git | PASS | 4/1 | 15 (512) | 0.72 / 1.00 | 0.0% | clean |
| 86 | `pr_holonet_kiosk.glb` | git | PASS | 3/3 | 15 (512) | 0.72 / 1.00 | 0.0% | clean |
| 87 | `pr_kor_salvage_rig.glb` | git | WARN | 5/1 | 17 (512) | 0.72 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x1 |
| 88 | `pr_kor_sith_obelisk.glb` | git | PASS | 3/1 | 13 (512) | 0.70 / 1.00 | 0.0% | clean |
| 89 | `pr_kor_tomb_brazier.glb` | git | WARN | 4/1 | 15 (512) | 0.70 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1 |
| 90 | `pr_mal_shadow_pylon.glb` | git | WARN | 5/0 | 17 (1024) | 0.72 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1 |
| 91 | `pr_mal_storm_brazier.glb` | git | PASS | 3/1 | 13 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 92 | `pr_mal_trayus_spire.glb` | git | WARN | 4/0 | 13 (1024) | 0.72 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1 |
| 93 | `pr_nar_bounty_kiosk.glb` | git | PASS | 3/4 | 17 (512) | 0.70 / 1.00 | 0.0% | clean |
| 94 | `pr_nar_bz_arch.glb` | git | PASS | 3/5 | 21 (512) | 0.72 / 1.00 | 0.0% | clean |
| 95 | `pr_nar_bz_crates.glb` | git | PASS | 7/2 | 28 (512) | 0.72 / 1.00 | 0.0% | clean |
| 96 | `pr_nar_cable_arch.glb` | git | PASS | 4/2 | 16 (512) | 0.70 / 1.00 | 0.0% | clean |
| 97 | `pr_nar_cargo_gantry.glb` | git | PASS | 3/2 | 17 (1024) | 0.74 / 1.00 | 0.0% | clean |
| 98 | `pr_nar_dock_crane.glb` | git | PASS | 3/2 | 17 (1024) | 0.74 / 1.00 | 0.0% | clean |
| 99 | `pr_nar_holo_billboard.glb` | git | PASS | 3/3 | 15 (512) | 0.72 / 1.00 | 0.0% | clean |
| 100 | `pr_nar_hutt_holopylon.glb` | git | PASS | 4/2 | 21 (1024) | 0.74 / 1.00 | 0.0% | clean |
| 101 | `pr_nar_neon_marquee.glb` | git | PASS | 4/3 | 18 (512) | 0.70 / 1.00 | 0.0% | clean |
| 102 | `pr_nar_neon_pillar.glb` | git | PASS | 3/3 | 15 (512) | 0.70 / 1.00 | 0.0% | clean |
| 103 | `pr_nar_reclaimed_stall.glb` | git | PASS | 6/2 | 22 (512) | 0.70 / 1.00 | 0.0% | clean |
| 104 | `pr_nar_refugee_barricade.glb` | git | PASS | 4/1 | 16 (1024) | 0.74 / 1.00 | 0.0% | clean |
| 105 | `pr_nar_refugee_canopy.glb` | git | PASS | 4/1 | 16 (1024) | 0.74 / 1.00 | 0.0% | clean |
| 106 | `pr_nar_shanty_awning.glb` | git | PASS | 6/1 | 20 (256) | 0.70 / 1.00 | 0.0% | clean |
| 107 | `pr_nar_sky_megatower.glb` | git | PASS | 3/3 | 22 (1024) | 0.74 / 1.00 | 0.0% | clean |
| 108 | `pr_nar_speeder.glb` | git | PASS | 3/4 | 18 (256) | 0.72 / 1.00 | 0.0% | clean |
| 109 | `pr_nar_stall_arm.glb` | git | PASS | 4/4 | 22 (512) | 0.72 / 1.00 | 0.0% | clean |
| 110 | `pr_nar_stall_sp.glb` | git | PASS | 7/2 | 30 (512) | 0.72 / 1.00 | 0.0% | clean |
| 111 | `pr_nar_vent_stack.glb` | git | PASS | 4/3 | 20 (256) | 0.70 / 1.00 | 0.0% | clean |
| 112 | `pr_npc_brianna.glb` | git | PASS | 8/0 | 24 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 113 | `pr_npc_hk47.glb` | git | WARN | 4/0 | 13 (1024) | 0.72 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1; FLAT_NORMAL_MAP[W]x1 |
| 114 | `pr_npc_hk50.glb` | git | WARN | 4/1 | 16 (1024) | 0.72 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1; FLAT_NORMAL_MAP[W]x1 |
| 115 | `pr_npc_hk51.glb` | git | WARN | 4/1 | 16 (1024) | 0.72 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1; FLAT_NORMAL_MAP[W]x1 |
| 116 | `pr_npc_meilin_korr.glb` | git | PASS | 7/1 | 21 (1024) | 0.28 / 1.00 | 0.0% | clean |
| 117 | `pr_npc_mikal.glb` | git | PASS | 7/0 | 21 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 118 | `pr_ond_bazaar_canopy.glb` | git | PASS | 5/1 | 19 (512) | 0.70 / 1.00 | 0.0% | clean |
| 119 | `pr_ond_diplomat.glb` | local | PASS | 2/0 | 6 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 120 | `pr_ond_iziz_barricade.glb` | git | WARN | 4/2 | 19 (512) | 0.70 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x1 |
| 121 | `pr_ond_plaza_lantern.glb` | git | PASS | 3/1 | 13 (512) | 0.70 / 1.00 | 0.0% | clean |
| 122 | `pr_ond_stage.glb` | git | PASS | 6/4 | 34 (512) | 0.72 / 1.00 | 0.0% | clean |
| 123 | `pr_per101_cavern_rib.glb` | git | PASS | 5/1 | 19 (512) | 0.70 / 1.00 | 0.0% | clean |
| 124 | `pr_per101_morgue_unit.glb` | git | WARN | 3/3 | 18 (512) | 0.72 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x1 |
| 125 | `pr_per101_sec_console.glb` | git | PASS | 5/3 | 24 (512) | 0.72 / 1.00 | 0.0% | clean |
| 126 | `pr_per101_viewport_frame.glb` | git | PASS | 5/2 | 22 (512) | 0.72 / 1.00 | 0.0% | clean |
| 127 | `pr_per105_bench.glb` | git | PASS | 6/0 | 18 (512) | 0.00 / 1.00 | 0.0% | clean |
| 128 | `pr_per105_blast_collapse.glb` | git | PASS | 5/1 | 18 (512) | 0.66 / 1.00 | 0.0% | clean |
| 129 | `pr_per105_cafe_barricade.glb` | git | PASS | 7/0 | 21 (512) | 0.00 / 1.00 | 0.0% | clean |
| 130 | `pr_per105_cryo_frost.glb` | git | PASS | 5/1 | 19 (512) | 0.58 / 1.00 | 0.0% | clean |
| 131 | `pr_per105_cryo_icicles.glb` | git | PASS | 3/1 | 13 (512) | 0.58 / 1.00 | 0.0% | clean |
| 132 | `pr_per105_dorm_prop.glb` | git | PASS | 8/0 | 24 (512) | 0.00 / 1.00 | 0.0% | clean |
| 133 | `pr_per105_mine_vent.glb` | git | PASS | 5/2 | 20 (512) | 0.66 / 1.00 | 0.0% | clean |
| 134 | `pr_per105_ring_rock.glb` | git | PASS | 5/1 | 19 (512) | 0.66 / 1.00 | 0.0% | clean |
| 135 | `pr_per105_wreck.glb` | git | PASS | 6/1 | 21 (512) | 0.66 / 1.00 | 0.0% | clean |
| 136 | `pr_per_asteroid_drift.glb` | git | PASS | 2/0 | 7 (1024) | 0.55 / 1.00 | 0.0% | clean |
| 137 | `pr_per_coup_barricade.glb` | git | PASS | 5/2 | 21 (512) | 0.68 / 1.00 | 0.0% | clean |
| 138 | `pr_per_docking_arms.glb` | git | PASS | 4/2 | 21 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 139 | `pr_per_fuel_catwalk_rib.glb` | git | PASS | 5/1 | 19 (512) | 0.70 / 1.00 | 0.0% | clean |
| 140 | `pr_per_fuel_main_pipe.glb` | git | PASS | 4/0 | 12 (512) | 0.00 / 1.00 | 0.0% | clean |
| 141 | `pr_per_fuel_manifold.glb` | git | PASS | 4/1 | 16 (512) | 0.74 / 1.00 | 0.0% | clean |
| 142 | `pr_per_fuel_sightglass.glb` | git | PASS | 3/4 | 24 (512) | 0.70 / 1.00 | 0.0% | clean |
| 143 | `pr_per_fuel_valve_manifold.glb` | git | PASS | 4/2 | 19 (512) | 0.66 / 1.00 | 0.0% | clean |
| 144 | `pr_per_harbinger_ext.glb` | git | PASS | 4/2 | 21 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 145 | `pr_per_kolto_stasis.glb` | git | PASS | 5/3 | 25 (512) | 0.68 / 1.00 | 0.0% | clean |
| 146 | `pr_per_med_debris.glb` | git | PASS | 6/1 | 22 (512) | 0.68 / 1.00 | 0.0% | clean |
| 147 | `pr_per_mining_gear.glb` | git | PASS | 6/2 | 26 (512) | 0.66 / 1.00 | 0.0% | clean |
| 148 | `pr_per_rock_arch.glb` | git | PASS | 4/1 | 16 (512) | 0.68 / 1.00 | 0.0% | clean |
| 149 | `pr_per_rock_wall.glb` | git | PASS | 4/0 | 13 (512) | 0.64 / 1.00 | 0.0% | clean |
| 150 | `pr_pir_beacon.glb` | git | PASS | 4/2 | 19 (512) | 0.72 / 1.00 | 0.0% | clean |
| 151 | `pr_pit_pylon.glb` | git | PASS | 3/3 | 17 (512) | 0.72 / 1.00 | 0.0% | clean |
| 152 | `pr_ring_door.glb` | git | PASS | 6/1 | 21 (512) | 0.70 / 1.00 | 0.0% | clean |
| 153 | `pr_ring_screen.glb` | git | PASS | 0/4 | 12 (512) | 0.70 / 1.00 | 0.0% | clean |
| 154 | `pr_sera_vane.glb` | git | PASS | 5/0 | 15 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 155 | `pr_swoop_paddock.glb` | git | PASS | 8/2 | 30 (1024) | 0.70 / 1.00 | 0.0% | clean |
| 156 | `pr_swp_monitor.glb` | git | PASS | 3/4 | 21 (1024) | 0.70 / 1.00 | 0.0% | clean |
| 157 | `pr_tact_holo.glb` | git | PASS | 3/2 | 16 (512) | 0.72 / 1.00 | 0.0% | clean |
| 158 | `pr_tel_acad_court_rib.glb` | git | PASS | 4/1 | 14 (1024) | 0.62 / 1.00 | 0.0% | clean |
| 159 | `pr_tel_acad_holocron_jedi.glb` | git | PASS | 4/1 | 14 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 160 | `pr_tel_acad_holocron_sith.glb` | git | PASS | 4/1 | 14 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 161 | `pr_tel_acad_ice_column.glb` | git | PASS | 4/1 | 14 (1024) | 0.62 / 1.00 | 0.0% | clean |
| 162 | `pr_tel_acad_marble_rib.glb` | git | PASS | 4/1 | 14 (1024) | 0.62 / 1.00 | 0.0% | clean |
| 163 | `pr_tel_alien_planter_low.glb` | git | PASS | 7/0 | 22 (512) | 0.55 / 1.00 | 0.0% | clean |
| 164 | `pr_tel_alien_planter_tall.glb` | git | PASS | 6/0 | 19 (512) | 0.50 / 1.00 | 0.0% | clean |
| 165 | `pr_tel_ascent_sky.glb` | git | WARN | 1/0 | 4 (1024) | 0.72 / 1.00 | 0.0% | FLAT_MR_MAP[W]x1; FLAT_NORMAL_MAP[W]x1 |
| 166 | `pr_tel_atrium_tree_a.glb` | local | PASS | 3/0 | 9 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 167 | `pr_tel_atrium_tree_b.glb` | local | PASS | 3/0 | 9 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 168 | `pr_tel_bachaani.glb` | git | PASS | 9/3 | 35 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 169 | `pr_tel_cantina_bar_hw.glb` | git | PASS | 8/1 | 29 (512) | 0.70 / 1.00 | 0.0% | clean |
| 170 | `pr_tel_cantina_barware.glb` | local | PASS | 4/5 | 27 (512) | 0.00 / 1.00 | 0.0% | clean |
| 171 | `pr_tel_cantina_tableware.glb` | local | PASS | 4/5 | 27 (512) | 0.00 / 1.00 | 0.0% | clean |
| 172 | `pr_tel_comm_console.glb` | git | PASS | 3/2 | 14 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 173 | `pr_tel_czerka_sign.glb` | git | PASS | 3/0 | 10 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 174 | `pr_tel_dojo_bookcase.glb` | git | WARN | 7/1 | 25 (512) | 0.64 / 1.00 | 0.0% | FLAT_NORMAL_MAP[W]x1 |
| 175 | `pr_tel_double_bed.glb` | git | PASS | 6/1 | 20 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 176 | `pr_tel_dxun_bed1.glb` | local | PASS | 5/0 | 15 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 177 | `pr_tel_dxun_bed2.glb` | local | PASS | 5/0 | 15 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 178 | `pr_tel_dxun_bed3.glb` | local | PASS | 5/0 | 15 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 179 | `pr_tel_dxun_bed4.glb` | local | PASS | 5/0 | 15 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 180 | `pr_tel_dxun_bed_west.glb` | local | PASS | 5/0 | 15 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 181 | `pr_tel_force_cage.glb` | git | PASS | 5/1 | 19 (512) | 0.68 / 1.00 | 0.0% | clean |
| 182 | `pr_tel_force_cage_bare.glb` | git | PASS | 3/1 | 13 (512) | 0.68 / 1.00 | 0.0% | clean |
| 183 | `pr_tel_fountain.glb` | local | PASS | 7/5 | 29 (512) | 0.65 / 1.00 | 0.0% | clean |
| 184 | `pr_tel_ith_bookcase.glb` | git | PASS | 3/4 | 23 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 185 | `pr_tel_ith_chodo_sanctuary.glb` | git | PASS | 12/0 | 37 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 186 | `pr_tel_ith_court_gardens.glb` | git | PASS | 12/0 | 37 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 187 | `pr_tel_ith_lights_court.glb` | local | PASS | 0/3 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 188 | `pr_tel_ith_lights_rec.glb` | local | PASS | 0/3 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 189 | `pr_tel_ith_reception_garden.glb` | git | PASS | 12/0 | 37 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 190 | `pr_tel_ith_vivarium_flora.glb` | git | PASS | 5/0 | 16 (512) | 0.55 / 1.00 | 0.0% | clean |
| 191 | `pr_tel_ith_vivarium_lab.glb` | git | PASS | 11/0 | 34 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 192 | `pr_tel_marble_fountain.glb` | local | PASS | 7/4 | 27 (512) | 0.65 / 1.00 | 0.0% | clean |
| 193 | `pr_tel_planter_large.glb` | git | PASS | 9/1 | 29 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 194 | `pr_tel_polar_door.glb` | git | PASS | 6/1 | 20 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 195 | `pr_tel_polar_glacier_crag.glb` | git | PASS | 3/0 | 9 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 196 | `pr_tel_potted_plant.glb` | git | PASS | 8/0 | 25 (512) | 0.55 / 1.00 | 0.0% | clean |
| 197 | `pr_tel_potted_urn.glb` | git | PASS | 7/0 | 22 (512) | 0.50 / 1.00 | 0.0% | clean |
| 198 | `pr_tel_reception_desk.glb` | git | PASS | 2/2 | 10 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 199 | `pr_tel_ring_room.glb` | git | PASS | 10/4 | 46 (1024) | 0.64 / 1.00 | 0.0% | clean |
| 200 | `pr_tel_surf_chaos_waste.glb` | git | PASS | 2/0 | 6 (1024) | 0.58 / 1.00 | 0.0% | clean |
| 201 | `pr_tel_surf_cliff_buttress_03.glb` | git | PASS | 3/0 | 9 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 202 | `pr_tel_surf_cliff_crag_01.glb` | git | PASS | 2/0 | 6 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 203 | `pr_tel_surf_cliff_spire_02.glb` | git | PASS | 2/0 | 6 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 204 | `pr_tel_surf_fern_01.glb` | git | PASS | 4/0 | 12 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 205 | `pr_tel_surf_shield_curtain.glb` | git | PASS | 0/2 | 2 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 206 | `pr_tel_surf_shield_pylon.glb` | git | PASS | 4/2 | 14 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 207 | `pr_tel_surf_shield_ray.glb` | git | PASS | 0/4 | 4 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 208 | `pr_tel_surf_swoop.glb` | git | PASS | 7/4 | 34 (1024) | 0.72 / 1.00 | 0.0% | clean |
| 209 | `pr_tel_surf_tree_01.glb` | git | PASS | 3/0 | 9 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 210 | `pr_tel_surf_tree_02.glb` | git | PASS | 3/0 | 9 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 211 | `pr_tel_surf_tree_03.glb` | git | PASS | 3/0 | 9 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 212 | `pr_tel_surf_wildflower_01.glb` | git | PASS | 4/0 | 12 (1024) | 0.00 / 1.00 | 0.0% | clean |
| 213 | `pr_tsf_arch_glb.glb` | git | PASS | 3/2 | 17 (512) | 0.70 / 1.00 | 0.0% | clean |
| 214 | `pr_tsf_wing_glb.glb` | git | PASS | 5/4 | 30 (512) | 0.70 / 1.00 | 0.0% | clean |
| 215 | `pr_wpn_double_sword.glb` | local | PASS | 2/1 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 216 | `pr_wpn_forcepike.glb` | git | PASS | 5/1 | 18 (512) | 0.70 / 1.00 | 0.0% | clean |
| 217 | `pr_wpn_gaffi.glb` | local | PASS | 2/1 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 218 | `pr_wpn_longsword.glb` | local | PASS | 2/1 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 219 | `pr_wpn_longsword_ornate.glb` | local | PASS | 2/1 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 220 | `pr_wpn_plasma_torch.glb` | git | PASS | 4/1 | 15 (256) | 0.70 / 1.00 | 0.0% | clean |
| 221 | `pr_wpn_qtrstaff.glb` | local | PASS | 2/1 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 222 | `pr_wpn_qtrstaff_electro.glb` | git | PASS | 3/1 | 12 (512) | 0.70 / 1.00 | 0.0% | clean |
| 223 | `pr_wpn_shortsword.glb` | local | PASS | 2/1 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 224 | `pr_wpn_shortsword_ryyk.glb` | local | PASS | 2/1 | 9 (512) | 0.00 / 1.00 | 0.0% | clean |
| 225 | `pr_wpn_stunbaton.glb` | git | PASS | 5/0 | 15 (256) | 0.70 / 1.00 | 0.0% | clean |
| 226 | `pr_wpn_stunbaton_heavy.glb` | git | PASS | 5/0 | 15 (256) | 0.70 / 1.00 | 0.0% | clean |
| 227 | `pr_wpn_vibro_double.glb` | git | PASS | 4/1 | 15 (512) | 0.70 / 1.00 | 0.0% | clean |
| 228 | `pr_wpn_vibro_double_sith.glb` | git | PASS | 4/1 | 15 (512) | 0.70 / 1.00 | 0.0% | clean |
| 229 | `pr_wpn_vibro_double_trand.glb` | git | PASS | 4/1 | 15 (512) | 0.70 / 1.00 | 0.0% | clean |
| 230 | `pr_wpn_vibro_double_zhaboka.glb` | git | PASS | 4/1 | 15 (512) | 0.70 / 1.00 | 0.0% | clean |
| 231 | `pr_wpn_vibroblade.glb` | git | PASS | 4/1 | 15 (512) | 0.70 / 1.00 | 0.0% | clean |
| 232 | `pr_wpn_vibroblade_elite.glb` | git | PASS | 4/1 | 15 (512) | 0.70 / 1.00 | 0.0% | clean |
| 233 | `pr_wpn_vibroblade_zabrak.glb` | git | PASS | 4/1 | 15 (512) | 0.70 / 1.00 | 0.0% | clean |
| 234 | `pr_wpn_vibrocutter.glb` | git | PASS | 4/1 | 15 (512) | 0.70 / 1.00 | 0.0% | clean |
| 235 | `pr_wpn_vibrosword.glb` | git | PASS | 4/1 | 15 (512) | 0.70 / 1.00 | 0.0% | clean |
| 236 | `pr_wpn_vibrosword_ancient.glb` | git | PASS | 4/1 | 15 (512) | 0.70 / 1.00 | 0.0% | clean |
| 237 | `pr_wpn_vibrosword_echani.glb` | git | PASS | 4/1 | 15 (512) | 0.70 / 1.00 | 0.0% | clean |
| 238 | `pr_wpn_vibrosword_mando.glb` | git | PASS | 4/1 | 15 (512) | 0.70 / 1.00 | 0.0% | clean |
| 239 | `pr_wpn_vibrosword_sith.glb` | git | PASS | 4/1 | 15 (512) | 0.70 / 1.00 | 0.0% | clean |
| 240 | `pr_wpn_waraxe.glb` | local | PASS | 3/1 | 12 (512) | 0.00 / 1.00 | 0.0% | clean |
| 241 | `pr_wpn_waraxe_arggarok.glb` | git | PASS | 5/1 | 18 (512) | 0.70 / 1.00 | 0.0% | clean |
| 242 | `pr_wpn_warblade.glb` | local | PASS | 3/1 | 12 (512) | 0.00 / 1.00 | 0.0% | clean |
