# Render, `wgpu`, Materials, Skyboxes & Asset Hygiene Invariants

Covers Odyssey material/alpha decoding, skyboxes & `.vis` room culling, window glass depth-writes, holograms, VFX shells, room-mesh pruning, `wgpu` device-lost recovery, and custom/vanilla asset loading.

---

## 1. Alpha Channels, Opaque DXT1, Skyboxes & `.vis` Culling

- **Reflectivity masks vs. surface opacity & opaque DXT1:**
  - Never treat alpha on `envmaptexture`, `"default"` cubemap, or bump-map materials as surface transparency (in Odyssey/D3D, DXT5/RGBA alpha encodes envmap reflectivity).
  - Distinguish opaque 3-color DXT1 (`GL_COMPRESSED_RGB_S3TC_DXT1_EXT`, `rgb=(0,0,0), a=255`) from 1-bit punch-through DXT1 (`RGBA`), and pass negative `alpha_ref` (`-1.0`) on opaque draws so dark pixels are never discarded.
- **`background_geometry = 1` trap (Gobs & `601dan` terrain):**
  - Dynamic Gobs (e.g., `DOR_PER03` `door1`/`door2`) must always draw with depth writes enabled.
  - In `601dan`, artists exported walkable ground/hill rooms (`groundroom1..5`, `hillKTop`, `hillJTop`, `hillGTop`, `hillAtop*`, `DAN_grass07`, some `lm=NONE`) with `background_geometry = 1` alongside skybox rooms (`601dane` `sky01..05`).
  - Gate Stage 0 (`NormalNoDepthWrite`) strictly on true skyboxes (`is_skybox_background_mesh`), keeping terrain in Stage 1 with depth writes enabled.
- **`.vis` room culling, `<model>a` backdrops & non-walkable placed cameras:**
  - Never `.vis`-cull a room Gob whose model name ends in `a` (e.g., `003ebo_a` stars/hyperspace tunnel/landed backdrops in `003ebo`): in vanilla `swkotor2.exe` (`Scene::vfunction29`), `CLASS_FILE_EVERYWHERE (0x100)` marks `<model>a` room Gobs always-visible even when `.vis` omits them from the camera's current room list (`scene_rooms.rs::part_culled` / `node_culled`).
  - In `gob_lights.rs::room_under_focus`, fall back to `room_index(..., true)` (`any_material`) when walkable-only lookup returns `-1` so placed cameras over non-walkable material 7 (e.g., `003ebo` Cam 2/14/29/32/42) never stay pinned to a stale room.
- **Room window glass depth-write Z-clipping trap (`gpu.rs` + `malachor_bridge.rs`):**
  - In `engine/render/src/gpu.rs`, room meshes (`stage == 1`) with `Blend::Normal` bind `PipelineKind::Normal` (`depth_write_enabled = true`).
  - Translucent bridge viewport glass (e.g., `151har01` `window` / `har_ds01`) therefore writes depth into the Z-buffer and clips exterior `Blend::Additive` explosions and fighter trails drawn behind the window.
  - Switch interactive viewport glass (`is_bridge_glass_item`) to clean depth-write-free `Blend::Additive` (stripping dirty opaque window textures) and enforce it via unit test (`bridge_window_glass_never_writes_depth_or_keeps_dirty_textures`).

---

## 2. Holograms, Decals, VFX Shells & Dress Lookups

- **Holograms, decals & `MODELTYPE = F` lip sync:**
  - Preserve explicit non-zero `c100` (`selfillumcolor`) keys on `decal 1` / additive FX meshes — never override to `Vec3::ONE` (which washes red mine domes white).
  - Scan *all* duplicate animation node names when matching material controllers (e.g., `v_mngas`'s duplicate `Sphere02`).
  - Apply `"talk"` visemes to **both** `body` and attached `head` so single-model (`F`) hologram officers animate their mouths.
  - High-frequency 1-texel scanline flipbooks (`Holotex`, 4 frames @ 15 fps) require: multi-frame unit-1 bind groups, mip-0 sampling (`textureSampleLevel(..., 0.0)`), unfogged fragment draws, and subtle alpha-derived emission modulation.
- **Rigid-body VFX shells, `.dds` dress lookups & duplicate-dress avoidance:**
  - Do not gate bumped-out VFX shells (`gpu.rs` & `scene.rs::shell_positions`) on `item.skin.is_some()` — droids (`c_mk2_drd`, `p_t3m4`, `p_hk47`) are rigid-body `PartTriMesh` Gobs whose shields (`VFX 2045`/`2040`), flames (`VFX 2062`), and stealth shells (`8002`) bump along static mesh normals.
  - For skinned meshes, reuse pass-1 skinned vertices (`shell_positions_from_skinned`) to avoid double-skinning.
  - Accept `.dds` alongside `.tga`/`.tpc` in `DressHost::exists`, and pass pre-computed dress into `creature_placed_with_dress` so `rebuild_look` does not call `dress::dress` twice.

---

## 3. Room-Mesh Pruning, Custom `.prmesh` Assets & Vanilla Asset-First Rule

- **Surgical room-mesh pruning (`154har`/`151har01.obj`) & zero-tear holoprojectors:**
  - Always measure exact world-space AABBs (`room_lyt_offset + local_verts`) of both target props and curved ceilings before pruning triangles from vanilla room meshes.
  - In `151har01.obj`, the curved bridge ceiling dips to `Z = 2.96..3.60` (a naive `min_z < 3.62` filter deletes 862 ceiling triangles and causes visible ceiling tearing), while `ANIMATED_bulbs01..03` span multiple consoles (requiring per-triangle AABB culling, not node-origin culling). Clamp rear desk pruning strictly to `max_z < 3.12` (narrow center stanchion `max_z < 3.46`).
  - Keep custom 3D holoprojector meshes separated by `>= 2.5 cm` with zero coplanar stacks and elevated clear of the base deck (`Z_world >= 1.12` above `0.95` base) to prevent z-fighting/tearing.
- **Custom scene load-time hygiene (`malachor_bridge.rs`):**
  - Pre-compile deduplicated binary `.prmesh` (`b"PRMS" + n_verts + n_indices + [f32;8]*V + [u32]*I`).
  - Cache `Rc<Geometry>` and `Rc<LoadedTexture>` in `thread_local!` maps, and cap baked custom TGAs to `1024×1024` / `512×512`.
  - Share one `Rc<Geometry>` across instanced ships/props via `Mat4::from_scale_rotation_translation(Vec3::splat(scale), ...)` instead of cloning vertices with `scale_geometry`.
- **Vanilla KOTOR II Asset-First Rule (zero blocky procedural props):**
  - Before authoring procedural GLB placeholders for props/vehicles, always query `placeables.2da` and `chitin.key` for authentic 2004 KOTOR II assets read in place:
    - `PLC_SwpBike1` (row `110`), `PLC_SwpBike2` (`111`), `PLC_SwpEngin` (`112`), `PLC_RepTab1` (`168`), `PLC_wrkTable` (`335`), `PLC_tools` (`329`), `PLC_pgen` (`314`), `PLC_barrel1/2` (`285`/`286`), `PLC_lockers` (`306`), `PLC_FootLker` (`39`), `PLC_Lbench` (`305`), `PLC_InfoTerm_b` (`349`), `PLC_CompPnl_b` (`347`), `PLC_SwpMon01..03` (`351..353`), plus hero racing bikes `v_swoop1` & `v_superbike` loaded at runtime via `Resources::model`/`Resources::texture`.
  - When custom modular architecture is genuinely required (e.g., covered side pit-stop bay `pr_swoop_paddock.glb`), bake `1024×1024` weathered durasteel PBR textures matching the planet's architectural palette (chamfered steel ribs, riveted floor grating, warm industrial recessed lamps, hazard chevrons) rather than flat solid-color boxes.

---

## 4. Live Driver Updates & Dual-GPU `wgpu` Recovery

- **Non-panicking device callbacks:** Install `device.set_device_lost_callback` and non-panicking `device.on_uncaptured_error` on *every* `wgpu::Device` (3D viewer and standalone GUI), or a live driver update / TDR (`DXGI_ERROR_DEVICE_REMOVED`) panics instead of recovering.
- **Clean full-stack rebuild on surface/device loss:**
  - On `SurfaceError::Lost | OutOfMemory | Other`, never call `surface.configure` on the dead device — flag device lost, rebuild `Instance + Surface + Adapter + Device` from one unified adapter/format choice, verify MSAA support, and re-upload GPU buffers.
  - Skip `0x0` minimized frames.
- **Shutdown & crash diagnostics:**
  - Poll `gpu.device.poll(wgpu::PollType::Wait)` in `Drop for Active` to avoid Vulkan unwind double-panic (`0xc0000409`).
  - Write panic backtraces to `%LOCALAPPDATA%\ProjectRedemption\crash.log`.
