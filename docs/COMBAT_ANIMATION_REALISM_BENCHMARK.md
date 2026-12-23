# Project Redemption — Combat Animation & Model Realism Benchmark

Side-by-side clean-room engineering comparison of Project Redemption's 83-clip combat animation suite (`s_redeemed_combat.mdl`), `RobeClothSim`, and 17 custom `.glb` props against **Jade Empire**, **Sleeping Dogs: Definitive Edition**, **Bully: Scholarship Edition**, and **Metal Gear Rising: Revengeance**.

## 1. Quantitative Baseline (`anim_interpret @ 60 Hz`)
- **Pack evaluated:** `s_redeemed_combat.mdl` on canonical `PMBIM` (80 nodes, `anim_scale = 1.060`).
- **Verdicts:** **83 / 83 `SHIP`**, `0 REWORK`, `0 FLOOR_CLIP`, `0.00 mm` structural bone stretch, `SOLE_Z = 0.003–0.006 m`, standing cloth shelf `8.8°–14.5°` across `g2r1..g2r7`.
- **Key realism edge cases uncovered beyond green math:**
  1. Single-frame teleport magnetism (`apply_target_magnetism` warping `0.95–1.15 m` in 0 ms) — **FIXED** (delegated strictly to smooth per-frame windup lunge).
  2. Ignored per-clip `hitstop_ms` (`35–140 ms` from `redeemed_combat.toml`) — **FIXED** (runtime now reads authored `hitstop_ms`, `HEAVY_HITSTOP_MAX_MS` raised to `140 ms`).
  3. Duplicate hardcoded `e_pos + Z*1.18` chest spark inside `damage_enemy` — **FIXED** (exact 3D swept contact bursts only).
  4. Coin-flip (`% 2`) enemy recoil ignoring strike direction and light torso hits — **FIXED** (true strike-vector vs. victim right-axis directional recoil on all landed hits).
  5. Guard dropping completely when moving — **FIXED** (moving guard now blends onto `LayerSlot::UpperBody`, matching *Bully*'s `UpperBody_ALL` guard).
  6. Slow `135 ms / 150 ms` combo/opener crossfades — **FIXED** (tightened to `80 ms / 95 ms` with quintic inertialization, closing in on *Jade Empire*'s `40 ms` split chaining).
  7. Global 2.8 Hz Furnace Boss HDR emissive strobe + `AO = 0.0` fallback blackening 5 Phase C/D `.glb` props — **FIXED** (strict glTF 2.0 `occlusionTexture` spec + Furnace-only pulse flag + weathered 3951 BBY post-war materials + MikkTSpace tangents).
  8. High-kick cloth clearance (`-0.014 m` on `rk_roundhouse`/`rk_ua_teep`) — **FIXED** (dynamic kick-scaled shin capsule expansion raised to `+0.062 m`).

## 2. Studio Animation & Character Authoring Backlog (Next-Pass Mocap & Blender)

| Priority | Deliverable | Benchmark Reference | Concrete Target |
| :---: | :--- | :--- | :--- |
| **P0** | Directional Enemy Hit-Reacts (`rk_hit_l/r/high/gut/low`, `rk_guard_brk_kneel`) | *Bully* `HitTree.cat`, *Jade Empire* `dmg*1`/`dmg*2` | Replace shared vanilla `g8d1` across 11/13 enemy archetypes with 5 directional 2-phase reactions. |
| **P0** | Figure-8 Exit Seam Polish (`rk_ls_l2 -> rk_ls_l3/sor/ata/juyo`, `rk_mak_l1 -> rk_ls_l4`) | *Metal Gear Rising: Revengeance* | Eliminate all 6/30 `MODERATE SEAM` handoffs (`BLADE_ANG = 66°`, `VEL_DOT = -0.96`). |
| **P0** | Re-author `rk_ls_parry` (`FLUID=68/100`) & Add `rk_ua_parry` | *MGR:R*, *Sleeping Dogs* | Add `+2.0f` pelvis lead, off-hand brace, and crisp wrist deflection (`ARC >= 45°`). |
| **P1** | Locomotion Start/Stop, 180° Pivot & Combat Strafe Clips | *Sleeping Dogs*, *Bully* `GlobalLoco.cat` | Add `rk_run_start`, `rk_run_stop`, `rk_pivot_180`, `rk_strafe_l/r/b`; add wrist spring to `rk_run_unarmed`. |
| **P1** | Deepen Pelvis-Lead Kinetic Chain (`+0.5f -> +2.0..+3.5f`) & `rk_mak_heartpiercer` speed | *Jade Empire*, *Sleeping Dogs* | Advance `pelvis_g` yaw 2–3 frames ahead of hands on 13 strikes; lift `rk_mak_heartpiercer` tip speed from `4.8` to `14 m/s`. |
| **P1** | Split Active + `*tran` Recovery Partners + Register 18 `rk_dw_*` / `rk_st_*` Clips | *Jade Empire* `*` + `*tran` | Activate true 40 ms `SplitClipChain` skipping and register dual-wield/saberstaff metadata in `redeemed_combat.toml`. |
| **P2** | Tier-3 Rigged Humanoid `.glb` Overrides + Per-Pixel Rim Shader for Vanilla Characters | *Jade Empire* `SkinRimLitVP` / `FabricLight` | Enable `ExtendedRigSolver` (`torsoMid_g`, `R/LforearmL_g`) and subtle grazing Fresnel rim separation in Redeemed mode. |
| **P3** | Paired Lethal Execution / Guard-Break Finishers & Walkmesh Wall-Splat | *Sleeping Dogs*, *Bully* `WALL_HIT` | Author 3–4 short paired attacker+victim finishers plus wall-impact knockback stagger. |
