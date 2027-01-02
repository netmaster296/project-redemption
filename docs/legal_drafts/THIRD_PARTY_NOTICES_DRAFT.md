# Third-Party Software Notices & Dependency Attribution -- `Project Redemption`

> ============================================================================
> DRAFT FOR IP ATTORNEY REVIEW -- NOT YET ACTIVE
> ============================================================================
> This draft notice file was deterministically generated from live
> `engine/Cargo.lock` ahead of the Wave 7.5 3-tier repository split.
> Before shipping official prebuilt binary releases (`redemption.exe`,
> `redemption-cli.exe`, `redemption-lobby.exe`) or activating
> `THIRD_PARTY_NOTICES.txt` at repository root, have qualified IP counsel
> review full upstream license text bundling and MPL-2.0 Sec. 3.3 notice
> placement.

## Deterministic Generation Provenance

- **Source Lockfile:** `engine/Cargo.lock`
- **Lockfile SHA-256:** `b0d1ee0584474c274114ff1e2d55cdb3368156169505000cc1fef58a1ab93b22`
- **Workspace Crates Parsed:** `32`
- **Direct External Crates:** `11`
- **Total Resolved External Packages:** `322`
- **MPL-2.0 Weak-Copyleft Crates (`symphonia*`):** `7`
- **Regeneration Command:**
  `python tools/qa/audit_tier_boundaries.py --repo . --gen-notices docs/legal_drafts/THIRD_PARTY_NOTICES_DRAFT.md`

---

## 1. License Compatibility Overview Across All 3 Wave 7.5 Tiers

All third-party Rust dependencies linked into `Project Redemption` remain
governed strictly by their respective upstream open-source licenses. Under
Section 8 of the Project Redemption Strong-Copyleft License (`PR-SCL v1.0`,
root `LICENSE`), unmodified standalone third-party dependencies are expressly
carved out from re-licensing and retain their upstream open-source rights
across every Wave 7.5 distribution layer:

1. **Tier 1 (Public Copyleft Classic Core -- `PR-SCL v1.0`):** Standalone
   Classic KOTOR II engine (`tsl-*` crates) + 5 neutral public Rust extension
   traits in the public `project-redemption` repository.
2. **Tier 2 (Private Reusable Cross-Project Engine Foundation -- `All Rights Reserved`):**
   Game-agnostic engine crates in private `pr-engine-foundation` (`0` `tsl-*`
   deps, `0` KOTOR/Star Wars literals, `0` Tier 3 coupling; links only
   permissive upstream crates such as `glam`, `bytemuck`, `toml_edit`, `gilrs`).
3. **Tier 3 (Openly Releasable KOTOR II Modded Experience & `pack/`):**
   KOTOR II-specific modded campaigns, quests, factions, adapters, and
   clean-room `pack/` assets, cleanly decoupled from private Tier 2 source so
   official prebuilt modded community releases (`redemption.exe`) and the
   open Tier 3 KOTOR II content layer preserve full upstream third-party
   attributions without exposing or copyleft-tainting Tier 2 foundation code.

- **Permissive Crates:** All non-MPL third-party crates are available under
  permissive open-source licenses (MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause,
  ISC, Zlib, Unlicense, 0BSD, CC0-1.0, and Unicode-3.0).
- **Multi-Licensed Permissive Election:** `r-efi 5.3.0` (`MIT OR Apache-2.0 OR LGPL-2.1-or-later`), `r-efi 6.0.0` (`MIT OR Apache-2.0 OR LGPL-2.1-or-later`) are multi-licensed
  upstream and are expressly elected and used by Project Redemption solely
  under their permissive `MIT` / `Apache-2.0` license options (NOT LGPL).
- **File-Level Weak Copyleft (`MPL-2.0`):** The unmodified `symphonia*` audio
  decoder crates used in Tier 1 `tsl-audio` are licensed under the Mozilla
  Public License 2.0 (`MPL-2.0`) and combined into a Larger Work pursuant to
  `MPL-2.0` Section 3.3 and `PR-SCL v1.0` Section 8.2 (see Section 2 below).

### License Expression Distribution (`engine/Cargo.lock`)

| Package Count | SPDX / Upstream License Expression |
| -: | :--- |
| 151 | `MIT OR Apache-2.0` |
| 68 | `MIT` |
| 16 | `Apache-2.0 OR MIT` |
| 14 | `Apache-2.0` |
| 14 | `MIT/Apache-2.0` |
| 7 | `Apache-2.0/MIT` |
| 7 | `MPL-2.0` |
| 6 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` |
| 4 | `MIT OR Apache-2.0 OR Zlib` |
| 4 | `Unlicense OR MIT` |
| 4 | `Zlib OR Apache-2.0 OR MIT` |
| 3 | `BSD-3-Clause` |
| 3 | `ISC` |
| 3 | `Zlib` |
| 2 | `BSD-2-Clause OR Apache-2.0 OR MIT` |
| 2 | `BSD-3-Clause OR MIT OR Apache-2.0` |
| 2 | `MIT OR Apache-2.0 OR LGPL-2.1-or-later` |
| 2 | `MIT OR Zlib OR Apache-2.0` |
| 2 | `Unlicense/MIT` |
| 1 | `(Apache-2.0 OR MIT) AND BSD-3-Clause` |
| 1 | `(MIT OR Apache-2.0) AND Unicode-3.0` |
| 1 | `0BSD OR MIT OR Apache-2.0` |
| 1 | `Apache-2.0 / MIT` |
| 1 | `Apache-2.0 AND MIT` |
| 1 | `BSD-2-Clause` |
| 1 | `BSD-2-Clause OR MIT OR Apache-2.0` |
| 1 | `CC0-1.0` |

---

## 2. Mandatory `MPL-2.0` Section 3.3 Larger Work & Source-Availability Notice (`symphonia*`)

The `tsl-audio` crate (Tier 1 KOTOR II Replication Core) statically links
unmodified upstream `symphonia*` crates for pure-Rust audio decoding
(runtime `mp3` playback decoding; plus `wav`, `adpcm`, and `pcm` in
`tsl-audio` `[dev-dependencies]` verification tests).

### Locked `symphonia*` Packages (`engine/Cargo.lock`)

| Crate | Version | License | Upstream Repository | Cargo.lock SHA-256 (Prefix) |
| :--- | :--- | :--- | :--- | :--- |
| `symphonia` | `0.5.5` | `MPL-2.0` | https://github.com/pdeljanov/Symphonia | `5773a4c030a19d9b` |
| `symphonia-bundle-mp3` | `0.5.5` | `MPL-2.0` | https://github.com/pdeljanov/Symphonia | `4872dd6bb56bf5ea` |
| `symphonia-codec-adpcm` | `0.5.5` | `MPL-2.0` | https://github.com/pdeljanov/Symphonia | `2dddc50e2bbea4cf` |
| `symphonia-codec-pcm` | `0.5.5` | `MPL-2.0` | https://github.com/pdeljanov/Symphonia | `4e89d716c01541ad` |
| `symphonia-core` | `0.5.5` | `MPL-2.0` | https://github.com/pdeljanov/Symphonia | `ea00cc4f79b7f6bb` |
| `symphonia-format-riff` | `0.5.5` | `MPL-2.0` | https://github.com/pdeljanov/Symphonia | `c2d7c3df0e7d94ef` |
| `symphonia-metadata` | `0.5.5` | `MPL-2.0` | https://github.com/pdeljanov/Symphonia | `36306ff42b9ffe6e` |

### `MPL-2.0` Section 3.3 Compliance & Source-Availability Statement

Pursuant to **Mozilla Public License, Version 2.0 (`MPL-2.0`) Section 3.3**
("Distribution of a Larger Work") and **`PR-SCL v1.0` Section 8.2**:

1. **Standalone Upstream Files Remain Under `MPL-2.0`:** The unmodified
   `symphonia*` source files linked into Project Redemption executables
   (public Tier 1 Classic builds, open Tier 3 KOTOR II modded builds, and
   official prebuilt `redemption.exe` community releases) are governed solely
   by the Mozilla Public License, v. 2.0 (`https://mozilla.org/MPL/2.0/`).
   Neither `PR-SCL v1.0` nor `LICENSE-PROPRIETARY` restricts or alters any
   recipient's rights under `MPL-2.0` with respect to those standalone
   upstream `symphonia*` files.
2. **Source Code Availability (Unmodified Upstream):** Complete, exact
   source code for every `symphonia*` crate version listed above is publicly
   available free of charge from:
   - Upstream GitHub Repository: `https://github.com/pdeljanov/Symphonia`
   - Crates.io Immutable Package Archives: `https://crates.io/crates/symphonia/0.5.5`
     (and each matching `symphonia-*` package URL, verifiable against the
     exact SHA-256 checksums pinned in `engine/Cargo.lock`).
   - Maintainer Written-Request Fallback: For at least three (3) years
     following distribution of any official binary release, any recipient
     may also obtain the exact unmodified `symphonia*` source archive free
     of charge via network link by emailing `netmaster296@gmail.com`.
3. **No Local Modifications to `MPL-2.0` Files:** Project Redemption does
   not vendor or modify any `symphonia*` source file. If any future release
   ever modifies an `MPL-2.0` file, all modifications to that file must be
   distributed in Source Code Form under `MPL-2.0` in full compliance with
   `MPL-2.0` Sections 3.1-3.2.

---

## 3. Direct Third-Party Rust Dependencies

| Crate | Version | License | Workspace Consumers | Upstream Repository | Lock SHA-256 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `bytemuck` | `1.25.2` | `Zlib OR Apache-2.0 OR MIT` | `tsl-render` (dependencies) | https://github.com/Lokathor/bytemuck | `95832e849adfb211` |
| `cpal` | `0.15.3` | `Apache-2.0` | `tsl-audio` (dependencies) | https://github.com/rustaudio/cpal | `873dab07c8f74307` |
| `flate2` | `1.1.10` | `MIT OR Apache-2.0` | `tsl-formats` (dependencies) | https://github.com/rust-lang/flate2-rs | `6e634e2e0ebac1ee` |
| `gilrs` | `0.11.2` | `Apache-2.0/MIT` | `tsl-render` (dependencies) | https://gitlab.com/gilrs-project/gilrs | `902fb00d3f6398e6` |
| `glam` | `0.30.10` | `MIT OR Apache-2.0` | `tsl-anim` (dependencies), `tsl-render` (dependencies) | https://github.com/bitshifter/glam-rs | `19fc433e8437a212` |
| `png` | `0.18.1` | `MIT OR Apache-2.0` | `tsl-cli` (dependencies), `tsl-render` (dependencies) | https://github.com/image-rs/image-png | `60769b8b31b2a9f2` |
| `pollster` | `1.0.1` | `Apache-2.0/MIT` | `tsl-render` (dependencies) | https://github.com/zesterer/pollster | `bc6355899e1c9462` |
| `symphonia` | `0.5.5` | `MPL-2.0` | `tsl-audio` (dependencies), `tsl-audio` (dev-dependencies) | https://github.com/pdeljanov/Symphonia | `5773a4c030a19d9b` |
| `toml_edit` | `0.25.17+spec-1.1.0` | `MIT OR Apache-2.0` | `tsl-anim` (dependencies), `tsl-render` (dependencies) | https://github.com/toml-rs/toml | `e3641d5bbb5349a7` |
| `wgpu` | `25.0.2` | `MIT OR Apache-2.0` | `tsl-render` (dependencies) | https://github.com/gfx-rs/wgpu | `ec8fb398f119472b` |
| `winit` | `0.30.13` | `Apache-2.0` | `tsl-render` (dependencies) | https://github.com/rust-windowing/winit | `a6755fa58a9f8350` |

---

## 4. Key Transitive Third-Party Crates & Multi-License Elections

| Crate | Version | License | Architectural Role / Election Note | Upstream URL |
| :--- | :--- | :--- | :--- | :--- |
| `ab_glyph` | `0.2.32` | `Apache-2.0` | TrueType/OpenType glyph rasterizer (UI font rendering) | https://github.com/alexheretic/ab-glyph |
| `alsa` | `0.9.1` | `Apache-2.0/MIT` | Linux ALSA audio backend (via cpal) | https://github.com/diwic/alsa-rs |
| `ash` | `0.38.0+1.3.281` | `MIT OR Apache-2.0` | Vulkan FFI bindings (via wgpu-hal) | https://github.com/ash-rs/ash |
| `bytemuck_derive` | `1.12.1` | `Zlib OR Apache-2.0 OR MIT` | Zero-copy Pod/Zeroable derive macros (via bytemuck) | https://github.com/Lokathor/bytemuck |
| `coreaudio-rs` | `0.11.3` | `MIT/Apache-2.0` | macOS CoreAudio backend (via cpal) | https://github.com/RustAudio/coreaudio-rs.git |
| `encoding_rs` | `0.8.42` | `(Apache-2.0 OR MIT) AND BSD-3-Clause` | Character encoding support (transitively required; multi-licensed) | https://github.com/hsivonen/encoding_rs |
| `fdeflate` | `0.3.7` | `MIT OR Apache-2.0` | Fast PNG DEFLATE decoder/encoder (via png) | https://github.com/image-rs/fdeflate |
| `gilrs-core` | `0.6.8` | `Apache-2.0/MIT` | Low-level gamepad HID backend (via gilrs) | https://gitlab.com/gilrs-project/gilrs |
| `glow` | `0.16.0` | `MIT OR Apache-2.0 OR Zlib` | OpenGL/GLES backend bindings (via wgpu-hal) | https://github.com/grovesNL/glow |
| `gpu-alloc` | `0.6.2` | `MIT OR Apache-2.0` | Vulkan/DX12 GPU memory suballocator (via wgpu-hal) | https://github.com/zakarumych/gpu-alloc |
| `gpu-allocator` | `0.27.0` | `MIT OR Apache-2.0` | Vulkan/DX12 GPU memory allocator (via wgpu-hal) | https://github.com/Traverse-Research/gpu-allocator |
| `libloading` | `0.8.9` | `ISC` | Dynamic library loader for GPU/audio drivers (ISC) | https://github.com/nagisa/rust_libloading/ |
| `metal` | `0.31.0` | `MIT OR Apache-2.0` | macOS Metal GPU bindings (via wgpu-hal) | https://github.com/gfx-rs/metal-rs |
| `miniz_oxide` | `0.8.9` | `MIT OR Zlib OR Apache-2.0` | Pure-Rust DEFLATE/zlib implementation (via flate2/png) | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide |
| `miniz_oxide` | `0.9.1` | `MIT OR Zlib OR Apache-2.0` | Pure-Rust DEFLATE/zlib implementation (via flate2/png) | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide |
| `naga` | `25.0.1` | `MIT OR Apache-2.0` | WGSL shader compiler and IR backend (via wgpu) | https://github.com/gfx-rs/wgpu/tree/trunk/naga |
| `r-efi` | `5.3.0` | `MIT OR Apache-2.0 OR LGPL-2.1-or-later` | UEFI bindings (elected under permissive MIT / Apache-2.0 option) | https://github.com/r-efi/r-efi |
| `r-efi` | `6.0.0` | `MIT OR Apache-2.0 OR LGPL-2.1-or-later` | UEFI bindings (elected under permissive MIT / Apache-2.0 option) | https://github.com/r-efi/r-efi |
| `raw-window-handle` | `0.6.2` | `MIT OR Apache-2.0 OR Zlib` | Cross-platform native window handle traits (via winit/wgpu) | https://github.com/rust-windowing/raw-window-handle |
| `rustix` | `0.38.44` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | Safe POSIX/Linux syscall bindings (via winit/calloop) | https://github.com/bytecodealliance/rustix |
| `rustix` | `1.1.5` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | Safe POSIX/Linux syscall bindings (via winit/calloop) | https://github.com/bytecodealliance/rustix |
| `symphonia-bundle-mp3` | `0.5.5` | `MPL-2.0` | MPL-2.0 MP3 audio decoder (via symphonia in tsl-audio) | https://github.com/pdeljanov/Symphonia |
| `symphonia-codec-adpcm` | `0.5.5` | `MPL-2.0` | MPL-2.0 ADPCM audio decoder (via symphonia dev-dep in tsl-audio) | https://github.com/pdeljanov/Symphonia |
| `symphonia-codec-pcm` | `0.5.5` | `MPL-2.0` | MPL-2.0 PCM audio decoder (via symphonia dev-dep in tsl-audio) | https://github.com/pdeljanov/Symphonia |
| `symphonia-core` | `0.5.5` | `MPL-2.0` | MPL-2.0 audio codec/container primitives (via symphonia in tsl-audio) | https://github.com/pdeljanov/Symphonia |
| `symphonia-format-riff` | `0.5.5` | `MPL-2.0` | MPL-2.0 WAV/RIFF container parser (via symphonia dev-dep in tsl-audio) | https://github.com/pdeljanov/Symphonia |
| `symphonia-metadata` | `0.5.5` | `MPL-2.0` | MPL-2.0 audio tag/metadata parser (via symphonia in tsl-audio) | https://github.com/pdeljanov/Symphonia |
| `tiny-skia` | `0.11.4` | `BSD-3-Clause` | CPU 2D path rasterizer (BSD-3-Clause, via winit/wayland) | https://github.com/RazrFalcon/tiny-skia |
| `unicode-ident` | `1.0.27` | `(MIT OR Apache-2.0) AND Unicode-3.0` | Unicode identifier tables (MIT/Apache-2.0 AND Unicode-3.0) | https://github.com/dtolnay/unicode-ident |
| `wgpu-core` | `25.0.2` | `MIT OR Apache-2.0` | WebGPU validation, tracking, and command recording (via wgpu) | https://github.com/gfx-rs/wgpu |
| `wgpu-hal` | `25.0.2` | `MIT OR Apache-2.0` | WebGPU hardware abstraction layer for DX12/Vulkan/Metal/GL (via wgpu) | https://github.com/gfx-rs/wgpu |
| `wgpu-types` | `25.0.0` | `MIT OR Apache-2.0` | Shared WebGPU descriptor and limit types (via wgpu) | https://github.com/gfx-rs/wgpu |
| `windows` | `0.54.0` | `MIT OR Apache-2.0` | Microsoft Win32/DX12 Rust bindings (via wgpu-hal/winit/cpal) | https://github.com/microsoft/windows-rs |
| `windows` | `0.58.0` | `MIT OR Apache-2.0` | Microsoft Win32/DX12 Rust bindings (via wgpu-hal/winit/cpal) | https://github.com/microsoft/windows-rs |
| `windows-sys` | `0.45.0` | `MIT OR Apache-2.0` | Microsoft Win32 FFI bindings (via winit/cpal/gilrs) | https://github.com/microsoft/windows-rs |
| `windows-sys` | `0.52.0` | `MIT OR Apache-2.0` | Microsoft Win32 FFI bindings (via winit/cpal/gilrs) | https://github.com/microsoft/windows-rs |
| `windows-sys` | `0.61.2` | `MIT OR Apache-2.0` | Microsoft Win32 FFI bindings (via winit/cpal/gilrs) | https://github.com/microsoft/windows-rs |
| `winnow` | `1.0.4` | `MIT` | Parser combinator library (via toml_edit) | https://github.com/winnow-rs/winnow |
| `zlib-rs` | `0.6.8` | `Zlib` | Pure-Rust zlib/DEFLATE engine (Zlib, via flate2) | https://github.com/trifectatechfoundation/zlib-rs |

---

## 5. Complete Deterministic `engine/Cargo.lock` Third-Party Inventory (322 Packages)

| # | Crate | Version | License | Upstream / Crates.io URL | Lock SHA-256 |
| -: | :--- | :--- | :--- | :--- | :--- |
| 1 | `ab_glyph` | `0.2.32` | `Apache-2.0` | https://github.com/alexheretic/ab-glyph | `01c0457472c38ea5` |
| 2 | `ab_glyph_rasterizer` | `0.1.10` | `Apache-2.0` | https://github.com/alexheretic/ab-glyph | `366ffbaa4442f468` |
| 3 | `adler2` | `2.0.1` | `0BSD OR MIT OR Apache-2.0` | https://github.com/oyvindln/adler2 | `320119579fcad9c2` |
| 4 | `ahash` | `0.8.12` | `MIT OR Apache-2.0` | https://github.com/tkaitchuck/ahash | `5a15f179cd60c458` |
| 5 | `aho-corasick` | `1.1.5` | `Unlicense OR MIT` | https://github.com/BurntSushi/aho-corasick | `c982642fa9e86060` |
| 6 | `alsa` | `0.9.1` | `Apache-2.0/MIT` | https://github.com/diwic/alsa-rs | `ed7572b7ba83a31e` |
| 7 | `alsa-sys` | `0.3.1` | `MIT` | https://github.com/diwic/alsa-sys | `db8fee663d06c4e3` |
| 8 | `android-activity` | `0.6.1` | `MIT OR Apache-2.0` | https://github.com/rust-mobile/android-activity | `0f2a1bb052857d5d` |
| 9 | `android-properties` | `0.2.2` | `MIT` | https://github.com/miklelappo/android-properties | `fc7eb209b1518d6b` |
| 10 | `android_system_properties` | `0.1.6` | `MIT OR Apache-2.0` | https://github.com/nical/android_system_properties | `ae221649c9976a6f` |
| 11 | `arrayref` | `0.3.9` | `BSD-2-Clause` | https://github.com/droundy/arrayref | `76a2e8124351fda1` |
| 12 | `arrayvec` | `0.7.8` | `MIT OR Apache-2.0` | https://github.com/bluss/arrayvec | `d3fb67a6e08acf24` |
| 13 | `as-raw-xcb-connection` | `1.0.1` | `MIT OR Apache-2.0` | https://github.com/psychon/as-raw-xcb-connection | `175571dd1d178ced` |
| 14 | `ash` | `0.38.0+1.3.281` | `MIT OR Apache-2.0` | https://github.com/ash-rs/ash | `0bb44936d800fea8` |
| 15 | `atomic-waker` | `1.1.2` | `Apache-2.0 OR MIT` | https://github.com/smol-rs/atomic-waker | `1505bd5d3d116872` |
| 16 | `autocfg` | `1.5.1` | `Apache-2.0 OR MIT` | https://github.com/cuviper/autocfg | `f2032f911046de80` |
| 17 | `bindgen` | `0.72.1` | `BSD-3-Clause` | https://github.com/rust-lang/rust-bindgen | `993776b509cfb49c` |
| 18 | `bit-set` | `0.8.0` | `Apache-2.0 OR MIT` | https://github.com/contain-rs/bit-set | `08807e080ed7f9d5` |
| 19 | `bit-vec` | `0.8.0` | `Apache-2.0 OR MIT` | https://github.com/contain-rs/bit-vec | `5e764a1d40d510da` |
| 20 | `bitflags` | `1.3.2` | `MIT/Apache-2.0` | https://github.com/bitflags/bitflags | `bef38d45163c2f1d` |
| 21 | `bitflags` | `2.13.2` | `MIT OR Apache-2.0` | https://github.com/bitflags/bitflags | `3ded4057c258ba19` |
| 22 | `block` | `0.1.6` | `MIT` | http://github.com/SSheldon/rust-block | `0d8c1fef690941d3` |
| 23 | `block2` | `0.5.1` | `MIT` | https://github.com/madsmtm/objc2 | `2c132eebf10f5cad` |
| 24 | `bumpalo` | `3.20.3` | `MIT OR Apache-2.0` | https://github.com/fitzgen/bumpalo | `72f5acc6cb2ba439` |
| 25 | `bytemuck` | `1.25.2` | `Zlib OR Apache-2.0 OR MIT` | https://github.com/Lokathor/bytemuck | `95832e849adfb211` |
| 26 | `bytemuck_derive` | `1.12.1` | `Zlib OR Apache-2.0 OR MIT` | https://github.com/Lokathor/bytemuck | `6a1f896587b6f2c0` |
| 27 | `bytes` | `1.12.1` | `MIT` | https://github.com/tokio-rs/bytes | `fc652a48c352aef3` |
| 28 | `calloop` | `0.13.0` | `MIT` | https://github.com/Smithay/calloop | `b99da2f8558ca23c` |
| 29 | `calloop-wayland-source` | `0.3.0` | `MIT` | https://github.com/smithay/calloop-wayland-source | `95a66a987056935f` |
| 30 | `cc` | `1.8.0` | `MIT OR Apache-2.0` | https://github.com/rust-lang/cc-rs | `6651c9ed80effdc7` |
| 31 | `cesu8` | `1.1.0` | `Apache-2.0/MIT` | https://github.com/emk/cesu8-rs | `6d43a04d8753f352` |
| 32 | `cexpr` | `0.6.0` | `Apache-2.0/MIT` | https://github.com/jethrogb/rust-cexpr | `6fac387a98bb7c37` |
| 33 | `cfg-if` | `1.0.5` | `MIT OR Apache-2.0` | https://github.com/rust-lang/cfg-if | `4e7648175b45a9a4` |
| 34 | `cfg_aliases` | `0.2.2` | `MIT` | https://github.com/katharostech/cfg_aliases | `f079e83a288787bc` |
| 35 | `clang-sys` | `1.9.1` | `Apache-2.0` | https://github.com/KyleMayes/clang-sys | `157a8ba7b480713b` |
| 36 | `codespan-reporting` | `0.12.0` | `Apache-2.0` | https://github.com/brendanzab/codespan | `fe6d2e5af09e8c8a` |
| 37 | `combine` | `4.6.9` | `MIT` | https://github.com/Marwes/combine | `4356eba697643549` |
| 38 | `concurrent-queue` | `2.5.0` | `Apache-2.0 OR MIT` | https://github.com/smol-rs/concurrent-queue | `4ca0197aee26d1ae` |
| 39 | `core-foundation` | `0.9.4` | `MIT OR Apache-2.0` | https://github.com/servo/core-foundation-rs | `91e195e091a93c46` |
| 40 | `core-foundation-sys` | `0.8.7` | `MIT OR Apache-2.0` | https://github.com/servo/core-foundation-rs | `773648b94d0e5d62` |
| 41 | `core-graphics` | `0.23.2` | `MIT OR Apache-2.0` | https://github.com/servo/core-foundation-rs | `c07782be35f9e114` |
| 42 | `core-graphics-types` | `0.1.3` | `MIT OR Apache-2.0` | https://github.com/servo/core-foundation-rs | `45390e6114f68f71` |
| 43 | `core_detect` | `1.0.0` | `MIT/Apache-2.0` | https://github.com/thomcc/core_detect | `7f8f80099a98041a` |
| 44 | `coreaudio-rs` | `0.11.3` | `MIT/Apache-2.0` | https://github.com/RustAudio/coreaudio-rs.git | `321077172d79c662` |
| 45 | `coreaudio-sys` | `0.2.18` | `MIT` | https://github.com/RustAudio/coreaudio-sys.git | `b9b4739a805a6275` |
| 46 | `cpal` | `0.15.3` | `Apache-2.0` | https://github.com/rustaudio/cpal | `873dab07c8f74307` |
| 47 | `crc32fast` | `1.5.2` | `MIT OR Apache-2.0` | https://github.com/srijs/rust-crc32fast | `01a7799fd6b852db` |
| 48 | `crossbeam-utils` | `0.8.23` | `MIT OR Apache-2.0` | https://github.com/crossbeam-rs/crossbeam | `a31eee39dddec833` |
| 49 | `crunchy` | `0.2.4` | `MIT` | https://github.com/eira-fransham/crunchy | `460fbee9c2c2f339` |
| 50 | `cursor-icon` | `1.2.0` | `MIT OR Apache-2.0 OR Zlib` | https://github.com/rust-windowing/cursor-icon | `f27ae1dd37df8621` |
| 51 | `dasp_sample` | `0.11.0` | `MIT OR Apache-2.0` | https://github.com/rustaudio/sample.git | `0c87e182de0887fd` |
| 52 | `dispatch` | `0.2.0` | `MIT` | http://github.com/SSheldon/rust-dispatch | `bd0c93bb4b0c6d9b` |
| 53 | `dlib` | `0.5.3` | `MIT` | https://github.com/elinorbgr/dlib | `ab8ecd87370524b4` |
| 54 | `document-features` | `0.2.12` | `MIT OR Apache-2.0` | https://github.com/slint-ui/document-features | `d4b8a88685455ed2` |
| 55 | `downcast-rs` | `1.2.1` | `MIT/Apache-2.0` | https://github.com/marcianx/downcast-rs | `75b325c5dbd37f80` |
| 56 | `dpi` | `0.1.2` | `Apache-2.0 AND MIT` | https://github.com/rust-windowing/winit | `d8b14ccef22fc6f5` |
| 57 | `either` | `1.19.0` | `MIT OR Apache-2.0` | https://github.com/rayon-rs/either | `0e9c71c2167ca323` |
| 58 | `encoding_rs` | `0.8.42` | `(Apache-2.0 OR MIT) AND BSD-3-Clause` | https://github.com/hsivonen/encoding_rs | `8e985e0451871ad2` |
| 59 | `equivalent` | `1.0.3` | `Apache-2.0 OR MIT` | https://github.com/indexmap-rs/equivalent | `00d174d5400e5e8f` |
| 60 | `errno` | `0.3.14` | `MIT OR Apache-2.0` | https://github.com/lambda-fairy/rust-errno | `39cab71617ae0d63` |
| 61 | `extended` | `0.1.0` | `MIT` | https://github.com/depp/extended-rs | `af9673d8203fcb07` |
| 62 | `fdeflate` | `0.3.7` | `MIT OR Apache-2.0` | https://github.com/image-rs/fdeflate | `1e6853b52649d4ac` |
| 63 | `find-msvc-tools` | `0.1.14` | `MIT OR Apache-2.0` | https://github.com/rust-lang/cc-rs | `aedcfb3409746edd` |
| 64 | `flate2` | `1.1.10` | `MIT OR Apache-2.0` | https://github.com/rust-lang/flate2-rs | `6e634e2e0ebac1ee` |
| 65 | `fnv` | `1.0.7` | `Apache-2.0 / MIT` | https://github.com/servo/rust-fnv | `3f9eec918d3f2406` |
| 66 | `foldhash` | `0.1.5` | `Zlib` | https://github.com/orlp/foldhash | `d9c4f5dac5e15c24` |
| 67 | `foreign-types` | `0.5.0` | `MIT/Apache-2.0` | https://github.com/sfackler/foreign-types | `d737d9aa519fb7b7` |
| 68 | `foreign-types-macros` | `0.2.4` | `MIT/Apache-2.0` | https://github.com/sfackler/foreign-types | `ea5190182e6915eb` |
| 69 | `foreign-types-shared` | `0.3.1` | `MIT/Apache-2.0` | https://github.com/sfackler/foreign-types | `aa9a19cbb55df587` |
| 70 | `futures-core` | `0.3.34` | `MIT OR Apache-2.0` | https://github.com/rust-lang/futures-rs | `92d699e522242e69` |
| 71 | `futures-task` | `0.3.34` | `MIT OR Apache-2.0` | https://github.com/rust-lang/futures-rs | `cd417de3d1d015fc` |
| 72 | `futures-util` | `0.3.34` | `MIT OR Apache-2.0` | https://github.com/rust-lang/futures-rs | `0d50a92467f8ba5d` |
| 73 | `gethostname` | `1.1.0` | `Apache-2.0` | https://codeberg.org/swsnr/gethostname.rs.git | `1bd49230192a3797` |
| 74 | `getrandom` | `0.3.4` | `MIT OR Apache-2.0` | https://github.com/rust-random/getrandom | `899def5c37c4fd7b` |
| 75 | `getrandom` | `0.4.3` | `MIT OR Apache-2.0` | https://github.com/rust-random/getrandom | `300e883d756b2e4e` |
| 76 | `gilrs` | `0.11.2` | `Apache-2.0/MIT` | https://gitlab.com/gilrs-project/gilrs | `902fb00d3f6398e6` |
| 77 | `gilrs-core` | `0.6.8` | `Apache-2.0/MIT` | https://gitlab.com/gilrs-project/gilrs | `dc7f0ce6237abcc0` |
| 78 | `gl_generator` | `0.14.0` | `Apache-2.0` | https://github.com/brendanzab/gl-rs/ | `1a95dfc23a2b4a9a` |
| 79 | `glam` | `0.30.10` | `MIT OR Apache-2.0` | https://github.com/bitshifter/glam-rs | `19fc433e8437a212` |
| 80 | `glob` | `0.3.4` | `MIT OR Apache-2.0` | https://github.com/rust-lang/glob | `e4eba85ea1d0a966` |
| 81 | `glow` | `0.16.0` | `MIT OR Apache-2.0 OR Zlib` | https://github.com/grovesNL/glow | `c5e5ea60d7041016` |
| 82 | `glutin_wgl_sys` | `0.6.1` | `Apache-2.0` | https://github.com/rust-windowing/glutin | `2c4ee00b289aba7a` |
| 83 | `gpu-alloc` | `0.6.2` | `MIT OR Apache-2.0` | https://github.com/zakarumych/gpu-alloc | `45cf04b2726f02df` |
| 84 | `gpu-alloc-types` | `0.3.1` | `MIT OR Apache-2.0` | https://github.com/zakarumych/gpu-alloc | `b2bbed164dd10ed5` |
| 85 | `gpu-allocator` | `0.27.0` | `MIT OR Apache-2.0` | https://github.com/Traverse-Research/gpu-allocator | `c151a2a5ef800297` |
| 86 | `gpu-descriptor` | `0.3.2` | `MIT OR Apache-2.0` | https://github.com/zakarumych/gpu-descriptor | `b89c83349105e373` |
| 87 | `gpu-descriptor-types` | `0.2.0` | `MIT OR Apache-2.0` | https://github.com/zakarumych/gpu-descriptor | `fdf242682df893b8` |
| 88 | `half` | `2.7.1` | `MIT OR Apache-2.0` | https://github.com/VoidStarKat/half-rs | `6ea2d84b969582b4` |
| 89 | `hashbrown` | `0.15.5` | `MIT OR Apache-2.0` | https://github.com/rust-lang/hashbrown | `9229cfe53dfd69f0` |
| 90 | `hashbrown` | `0.17.1` | `MIT OR Apache-2.0` | https://github.com/rust-lang/hashbrown | `ed5909b6e89a2db4` |
| 91 | `heck` | `0.5.0` | `MIT OR Apache-2.0` | https://github.com/withoutboats/heck | `2304e00983f87ffb` |
| 92 | `hermit-abi` | `0.5.3` | `MIT OR Apache-2.0` | https://github.com/hermit-os/hermit-rs | `e17592d60ebacc7d` |
| 93 | `hexf-parse` | `0.2.1` | `CC0-1.0` | https://github.com/lifthrasiir/hexf | `dfa686283ad6dd06` |
| 94 | `indexmap` | `2.14.2` | `Apache-2.0 OR MIT` | https://github.com/indexmap-rs/indexmap | `cc4e190f5d26ca70` |
| 95 | `inotify` | `0.11.5` | `ISC` | https://github.com/hannobraun/inotify-rs | `4cc00ea907cab495` |
| 96 | `inotify-sys` | `0.1.8` | `ISC` | https://github.com/hannobraun/inotify-sys | `c033f80b2c113cdf` |
| 97 | `itertools` | `0.13.0` | `MIT OR Apache-2.0` | https://github.com/rust-itertools/itertools | `413ee7dfc52ee1a4` |
| 98 | `jni` | `0.21.1` | `MIT/Apache-2.0` | https://github.com/jni-rs/jni-rs | `1a87aa2bb7d2af34` |
| 99 | `jni` | `0.22.4` | `MIT OR Apache-2.0` | https://github.com/jni-rs/jni-rs | `5efd9a482cf3a427` |
| 100 | `jni-macros` | `0.22.4` | `MIT OR Apache-2.0` | https://github.com/jni-rs/jni-rs | `a00109accc170f0b` |
| 101 | `jni-sys` | `0.3.1` | `MIT OR Apache-2.0` | https://github.com/jni-rs/jni-sys | `41a652e1f9b6e027` |
| 102 | `jni-sys` | `0.4.1` | `MIT OR Apache-2.0` | https://github.com/jni-rs/jni-sys | `c6377a88cb3910be` |
| 103 | `jni-sys-macros` | `0.4.1` | `MIT OR Apache-2.0` | https://github.com/jni-rs/jni-sys | `38c0b942f458fe50` |
| 104 | `jobserver` | `0.1.35` | `MIT OR Apache-2.0` | https://github.com/rust-lang/jobserver-rs | `1c00acbd29eabad4` |
| 105 | `js-sys` | `0.3.106` | `MIT OR Apache-2.0` | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/js-sys | `7883d941dae510fb` |
| 106 | `khronos-egl` | `6.0.0` | `MIT/Apache-2.0` | https://github.com/timothee-haudebourg/khronos-egl | `6aae1df220ece3c0` |
| 107 | `khronos_api` | `3.1.0` | `Apache-2.0` | https://github.com/brendanzab/gl-rs/ | `e2db585e1d738fc7` |
| 108 | `lazy_static` | `1.5.1` | `MIT OR Apache-2.0` | https://github.com/rust-lang-nursery/lazy-static.rs | `20870f649af7073d` |
| 109 | `libc` | `0.2.190` | `MIT OR Apache-2.0` | https://github.com/rust-lang/libc | `ce5d3ddc6d3fa000` |
| 110 | `libloading` | `0.8.9` | `ISC` | https://github.com/nagisa/rust_libloading/ | `d7c4b02199fee7c5` |
| 111 | `libm` | `0.2.16` | `MIT` | https://github.com/rust-lang/compiler-builtins | `b6d2cec3eae94f9f` |
| 112 | `libredox` | `0.1.25` | `MIT` | https://gitlab.redox-os.org/redox-os/libredox.git | `61ff90caf6077a80` |
| 113 | `libudev-sys` | `0.1.4` | `MIT` | https://github.com/dcuddeback/libudev-sys | `3c8469b4a23b962c` |
| 114 | `linux-raw-sys` | `0.12.1` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | https://github.com/sunfishcode/linux-raw-sys | `32a66949e030da00` |
| 115 | `linux-raw-sys` | `0.4.15` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | https://github.com/sunfishcode/linux-raw-sys | `d26c52dbd32dccf2` |
| 116 | `litrs` | `1.0.1` | `MIT OR Apache-2.0` | https://github.com/LukasKalbertodt/litrs | `4744e383959f0db8` |
| 117 | `lock_api` | `0.4.14` | `MIT OR Apache-2.0` | https://github.com/Amanieu/parking_lot | `224399e74b87b5f3` |
| 118 | `log` | `0.4.34` | `MIT OR Apache-2.0` | https://github.com/rust-lang/log | `f9f8bd3e56ce4dfc` |
| 119 | `mach2` | `0.4.3` | `BSD-2-Clause OR MIT OR Apache-2.0` | https://github.com/JohnTitor/mach2 | `d640282b302c0bb0` |
| 120 | `malloc_buf` | `0.0.6` | `MIT` | https://github.com/SSheldon/malloc_buf | `62bb907fe88d54d8` |
| 121 | `memchr` | `2.8.3` | `Unlicense OR MIT` | https://github.com/BurntSushi/memchr | `cf8baf1c55e62ffc` |
| 122 | `memmap2` | `0.9.11` | `MIT OR Apache-2.0` | https://github.com/RazrFalcon/memmap2-rs | `d1219ed1b7f229ee` |
| 123 | `metal` | `0.31.0` | `MIT OR Apache-2.0` | https://github.com/gfx-rs/metal-rs | `f569fb946490b574` |
| 124 | `minimal-lexical` | `0.2.1` | `MIT/Apache-2.0` | https://github.com/Alexhuszagh/minimal-lexical | `68354c5c6bd36d73` |
| 125 | `miniz_oxide` | `0.8.9` | `MIT OR Zlib OR Apache-2.0` | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide | `1fa76a2c86f704bd` |
| 126 | `miniz_oxide` | `0.9.1` | `MIT OR Zlib OR Apache-2.0` | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide | `b63fbc4a50860e98` |
| 127 | `multiversion_no_op` | `1.0.0` | `Apache-2.0 OR MIT` | https://github.com/hsivonen/multiversion_no_op | `743fb55ba31b18fb` |
| 128 | `naga` | `25.0.1` | `MIT OR Apache-2.0` | https://github.com/gfx-rs/wgpu/tree/trunk/naga | `2b977c445f26e497` |
| 129 | `ndk` | `0.8.0` | `MIT OR Apache-2.0` | https://github.com/rust-mobile/ndk | `2076a31b7010b17a` |
| 130 | `ndk` | `0.9.0` | `MIT OR Apache-2.0` | https://github.com/rust-mobile/ndk | `c3f42e7bbe13d351` |
| 131 | `ndk-context` | `0.1.1` | `MIT OR Apache-2.0` | https://github.com/rust-windowing/android-ndk-rs | `27b02d87554356db` |
| 132 | `ndk-sys` | `0.5.0+25.2.9519653` | `MIT OR Apache-2.0` | https://github.com/rust-mobile/ndk | `8c196769dd60fd4f` |
| 133 | `ndk-sys` | `0.6.0+11769913` | `MIT OR Apache-2.0` | https://github.com/rust-mobile/ndk | `ee6cda3051665f1f` |
| 134 | `nix` | `0.31.3` | `MIT` | https://github.com/nix-rust/nix | `cf20d2fde8ff3863` |
| 135 | `nom` | `7.1.3` | `MIT` | https://github.com/Geal/nom | `d273983c5a657a70` |
| 136 | `num-derive` | `0.4.2` | `MIT OR Apache-2.0` | https://github.com/rust-num/num-derive | `ed3955f1a9c7c0c1` |
| 137 | `num-traits` | `0.2.19` | `MIT OR Apache-2.0` | https://github.com/rust-num/num-traits | `071dfc062690e90b` |
| 138 | `num_enum` | `0.7.6` | `BSD-3-Clause OR MIT OR Apache-2.0` | https://github.com/illicitonion/num_enum | `5d0bca838442ec21` |
| 139 | `num_enum_derive` | `0.7.6` | `BSD-3-Clause OR MIT OR Apache-2.0` | https://github.com/illicitonion/num_enum | `680998035259dcfc` |
| 140 | `objc` | `0.2.7` | `MIT` | http://github.com/SSheldon/rust-objc | `915b1b472bc21c53` |
| 141 | `objc-sys` | `0.3.5` | `MIT` | https://github.com/madsmtm/objc2 | `cdb91bdd390c7ce1` |
| 142 | `objc2` | `0.5.3` | `MIT` | https://github.com/madsmtm/objc2 | `19d5490aaf8f1d7c` |
| 143 | `objc2-app-kit` | `0.2.2` | `MIT` | https://github.com/madsmtm/objc2 | `e4e89ad9e3d7d297` |
| 144 | `objc2-cloud-kit` | `0.2.2` | `MIT` | https://github.com/madsmtm/objc2 | `74dd3b56391c7a05` |
| 145 | `objc2-contacts` | `0.2.2` | `MIT` | https://github.com/madsmtm/objc2 | `a5ff520e9c33812f` |
| 146 | `objc2-core-data` | `0.2.2` | `MIT` | https://github.com/madsmtm/objc2 | `617fbf49e071c178` |
| 147 | `objc2-core-foundation` | `0.3.2` | `Zlib OR Apache-2.0 OR MIT` | https://github.com/madsmtm/objc2 | `2a180dd8642fa45c` |
| 148 | `objc2-core-image` | `0.2.2` | `MIT` | https://github.com/madsmtm/objc2 | `55260963a527c99f` |
| 149 | `objc2-core-location` | `0.2.2` | `MIT` | https://github.com/madsmtm/objc2 | `000cfee34e683244` |
| 150 | `objc2-encode` | `4.1.0` | `MIT` | https://github.com/madsmtm/objc2 | `ef25abbcd74fb260` |
| 151 | `objc2-foundation` | `0.2.2` | `MIT` | https://github.com/madsmtm/objc2 | `0ee638a5da379932` |
| 152 | `objc2-io-kit` | `0.3.2` | `Zlib OR Apache-2.0 OR MIT` | https://github.com/madsmtm/objc2 | `33fafba39597d6dc` |
| 153 | `objc2-link-presentation` | `0.2.2` | `MIT` | https://github.com/madsmtm/objc2 | `a1a1ae721c5e35be` |
| 154 | `objc2-metal` | `0.2.2` | `MIT` | https://github.com/madsmtm/objc2 | `dd0cba1276f60239` |
| 155 | `objc2-quartz-core` | `0.2.2` | `MIT` | https://github.com/madsmtm/objc2 | `e42bee7bff906b14` |
| 156 | `objc2-symbols` | `0.2.2` | `MIT` | https://github.com/madsmtm/objc2 | `0a684efe3dec1b30` |
| 157 | `objc2-ui-kit` | `0.2.2` | `MIT` | https://github.com/madsmtm/objc2 | `b8bb46798b20cd6b` |
| 158 | `objc2-uniform-type-identifiers` | `0.2.2` | `MIT` | https://github.com/madsmtm/objc2 | `44fa5f9748dbfe1c` |
| 159 | `objc2-user-notifications` | `0.2.2` | `MIT` | https://github.com/madsmtm/objc2 | `76cfcbf642358e86` |
| 160 | `oboe` | `0.6.1` | `Apache-2.0` | https://github.com/katyo/oboe-rs | `e8b61bebd49e5d43` |
| 161 | `oboe-sys` | `0.6.1` | `Apache-2.0` | https://github.com/katyo/oboe-rs | `6c8bb09a4a2b1d66` |
| 162 | `once_cell` | `1.21.4` | `MIT OR Apache-2.0` | https://github.com/matklad/once_cell | `9f7c3e4beb33f85d` |
| 163 | `orbclient` | `0.3.55` | `MIT` | https://gitlab.redox-os.org/redox-os/orbclient | `5df339f526ea9a60` |
| 164 | `ordered-float` | `4.6.0` | `MIT` | https://github.com/reem/rust-ordered-float | `7bb71e1b3fa6ca1c` |
| 165 | `owned_ttf_parser` | `0.25.1` | `Apache-2.0` | https://github.com/alexheretic/owned-ttf-parser | `36820e9051aca101` |
| 166 | `parking_lot` | `0.12.5` | `MIT OR Apache-2.0` | https://github.com/Amanieu/parking_lot | `93857453250e3077` |
| 167 | `parking_lot_core` | `0.9.12` | `MIT OR Apache-2.0` | https://github.com/Amanieu/parking_lot | `2621685985a2ebf1` |
| 168 | `paste` | `1.0.15` | `MIT OR Apache-2.0` | https://github.com/dtolnay/paste | `57c0d7b74b563b49` |
| 169 | `percent-encoding` | `2.3.2` | `MIT OR Apache-2.0` | https://github.com/servo/rust-url/ | `9b4f627cb1b25917` |
| 170 | `pin-project` | `1.1.13` | `Apache-2.0 OR MIT` | https://github.com/taiki-e/pin-project | `2466b2336ed02bcd` |
| 171 | `pin-project-internal` | `1.1.13` | `Apache-2.0 OR MIT` | https://github.com/taiki-e/pin-project | `c96395f0a926bc13` |
| 172 | `pin-project-lite` | `0.2.17` | `Apache-2.0 OR MIT` | https://github.com/taiki-e/pin-project-lite | `a89322df9ebe1c15` |
| 173 | `pkg-config` | `0.3.34` | `MIT OR Apache-2.0` | https://github.com/rust-lang/pkg-config-rs | `f6b464fbc74e149a` |
| 174 | `plain` | `0.2.3` | `MIT/Apache-2.0` | https://github.com/randomites/plain | `b4596b6d070b2711` |
| 175 | `png` | `0.18.1` | `MIT OR Apache-2.0` | https://github.com/image-rs/image-png | `60769b8b31b2a9f2` |
| 176 | `polling` | `3.11.0` | `Apache-2.0 OR MIT` | https://github.com/smol-rs/polling | `5d0e4f59085d47d8` |
| 177 | `pollster` | `1.0.1` | `Apache-2.0/MIT` | https://github.com/zesterer/pollster | `bc6355899e1c9462` |
| 178 | `portable-atomic` | `1.15.0` | `Apache-2.0 OR MIT` | https://github.com/taiki-e/portable-atomic | `05c8b63e8d9609db` |
| 179 | `presser` | `0.3.1` | `MIT OR Apache-2.0` | https://github.com/EmbarkStudios/presser | `e8cf8e6a8aa66ce3` |
| 180 | `proc-macro-crate` | `3.5.0` | `MIT OR Apache-2.0` | https://github.com/bkchr/proc-macro-crate | `e67ba7e9b2b56446` |
| 181 | `proc-macro2` | `1.0.107` | `MIT OR Apache-2.0` | https://github.com/dtolnay/proc-macro2 | `985e7ec9bb745e6c` |
| 182 | `profiling` | `1.0.18` | `MIT OR Apache-2.0` | https://github.com/aclysma/profiling | `3d595e54a326bc53` |
| 183 | `quick-xml` | `0.41.0` | `MIT` | https://github.com/tafia/quick-xml | `e660451e55124f79` |
| 184 | `quote` | `1.0.47` | `MIT OR Apache-2.0` | https://github.com/dtolnay/quote | `1fbf4db142a473a8` |
| 185 | `r-efi` | `5.3.0` | `MIT OR Apache-2.0 OR LGPL-2.1-or-later` | https://github.com/r-efi/r-efi | `69cdb34c158ceb28` |
| 186 | `r-efi` | `6.0.0` | `MIT OR Apache-2.0 OR LGPL-2.1-or-later` | https://github.com/r-efi/r-efi | `f8dcc9c7d52a8116` |
| 187 | `range-alloc` | `0.1.5` | `MIT OR Apache-2.0` | https://github.com/gfx-rs/range-alloc | `ca45419789ae5a78` |
| 188 | `raw-window-handle` | `0.6.2` | `MIT OR Apache-2.0 OR Zlib` | https://github.com/rust-windowing/raw-window-handle | `20675572f6f24e9e` |
| 189 | `redox_syscall` | `0.4.1` | `MIT` | https://gitlab.redox-os.org/redox-os/syscall | `4722d768eff46b75` |
| 190 | `redox_syscall` | `0.5.18` | `MIT` | https://gitlab.redox-os.org/redox-os/syscall | `ed2bf2547551a705` |
| 191 | `redox_syscall` | `0.9.5` | `MIT` | https://gitlab.redox-os.org/redox-os/kernel | `580c875845b41ecb` |
| 192 | `regex` | `1.13.1` | `MIT OR Apache-2.0` | https://github.com/rust-lang/regex | `f020237b6c8eed93` |
| 193 | `regex-automata` | `0.4.18` | `MIT OR Apache-2.0` | https://github.com/rust-lang/regex | `ad8553b9b2641325` |
| 194 | `regex-syntax` | `0.8.11` | `MIT OR Apache-2.0` | https://github.com/rust-lang/regex | `d6f6ff9a378485b2` |
| 195 | `renderdoc-sys` | `1.1.0` | `MIT OR Apache-2.0` | https://github.com/ebkalderon/renderdoc-rs | `19b30a45b0cd0bcc` |
| 196 | `rustc-hash` | `1.1.0` | `Apache-2.0/MIT` | https://github.com/rust-lang-nursery/rustc-hash | `08d43f7aa6b08d49` |
| 197 | `rustc-hash` | `2.1.3` | `Apache-2.0 OR MIT` | https://github.com/rust-lang/rustc-hash | `6b1e7f9a428571be` |
| 198 | `rustc_version` | `0.4.1` | `MIT OR Apache-2.0` | https://github.com/djc/rustc-version-rs | `cfcb3a22ef46e85b` |
| 199 | `rustix` | `0.38.44` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | https://github.com/bytecodealliance/rustix | `fdb5bc1ae2baa591` |
| 200 | `rustix` | `1.1.5` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | https://github.com/bytecodealliance/rustix | `891efababe418670` |
| 201 | `rustversion` | `1.0.23` | `MIT OR Apache-2.0` | https://github.com/dtolnay/rustversion | `cf54715a573b99ac` |
| 202 | `same-file` | `1.0.6` | `Unlicense/MIT` | https://github.com/BurntSushi/same-file | `93fc1dc3aaa9bfed` |
| 203 | `scoped-tls` | `1.0.1` | `MIT/Apache-2.0` | https://github.com/alexcrichton/scoped-tls | `e1cf6437eb19a8f4` |
| 204 | `scopeguard` | `1.2.0` | `MIT OR Apache-2.0` | https://github.com/bluss/scopeguard | `94143f37725109f9` |
| 205 | `sctk-adwaita` | `0.10.1` | `MIT` | https://github.com/PolyMeilex/sctk-adwaita | `b6277f0217056f77` |
| 206 | `semver` | `1.0.28` | `MIT OR Apache-2.0` | https://github.com/dtolnay/semver | `8a7852d02fc84898` |
| 207 | `serde` | `1.0.229` | `MIT OR Apache-2.0` | https://github.com/serde-rs/serde | `4148590afebada38` |
| 208 | `serde_core` | `1.0.229` | `MIT OR Apache-2.0` | https://github.com/serde-rs/serde | `67dca2c9c51e58a4` |
| 209 | `serde_derive` | `1.0.229` | `MIT OR Apache-2.0` | https://github.com/serde-rs/serde | `e7a5d71263a5a7d4` |
| 210 | `shlex` | `1.3.0` | `MIT OR Apache-2.0` | https://github.com/comex/rust-shlex | `0fda2ff0d084019b` |
| 211 | `shlex` | `2.0.1` | `MIT OR Apache-2.0` | https://github.com/comex/rust-shlex | `f8fadd59c855ef20` |
| 212 | `simd-adler32` | `0.3.10` | `MIT` | https://github.com/mcountryman/simd-adler32 | `3a219298ac11a56e` |
| 213 | `simd_cesu8` | `1.2.0` | `Apache-2.0 OR MIT` | https://github.com/seancroach/simd_cesu8 | `11031e251abf8611` |
| 214 | `simdutf8` | `0.1.5` | `MIT OR Apache-2.0` | https://github.com/rusticstuff/simdutf8 | `e3a9fe34e3e7a503` |
| 215 | `slab` | `0.4.12` | `MIT` | https://github.com/tokio-rs/slab | `0c790de23124f9ab` |
| 216 | `slotmap` | `1.1.1` | `Zlib` | https://github.com/orlp/slotmap | `bdd58c3c93c3d278` |
| 217 | `smallvec` | `1.16.3` | `MIT OR Apache-2.0` | https://github.com/servo/rust-smallvec | `5b3dc8af474f516a` |
| 218 | `smithay-client-toolkit` | `0.19.2` | `MIT` | https://github.com/smithay/client-toolkit | `3457dea1f0eb631b` |
| 219 | `smol_str` | `0.2.2` | `MIT OR Apache-2.0` | https://github.com/rust-analyzer/smol_str | `dd538fb6910ac109` |
| 220 | `spirv` | `0.3.0+sdk-1.3.268.0` | `Apache-2.0` | https://github.com/gfx-rs/rspirv | `eda41003dc442905` |
| 221 | `static_assertions` | `1.1.0` | `MIT OR Apache-2.0` | https://github.com/nvzqz/static-assertions-rs | `a2eb9349b6444b32` |
| 222 | `strict-num` | `0.1.1` | `MIT` | https://github.com/RazrFalcon/strict-num | `6637bab7722d379c` |
| 223 | `strum` | `0.26.3` | `MIT` | https://github.com/Peternator7/strum | `8fec0f0aef304996` |
| 224 | `strum_macros` | `0.26.4` | `MIT` | https://github.com/Peternator7/strum | `4c6bee85a5a24955` |
| 225 | `symphonia` | `0.5.5` | `MPL-2.0` | https://github.com/pdeljanov/Symphonia | `5773a4c030a19d9b` |
| 226 | `symphonia-bundle-mp3` | `0.5.5` | `MPL-2.0` | https://github.com/pdeljanov/Symphonia | `4872dd6bb56bf5ea` |
| 227 | `symphonia-codec-adpcm` | `0.5.5` | `MPL-2.0` | https://github.com/pdeljanov/Symphonia | `2dddc50e2bbea4cf` |
| 228 | `symphonia-codec-pcm` | `0.5.5` | `MPL-2.0` | https://github.com/pdeljanov/Symphonia | `4e89d716c01541ad` |
| 229 | `symphonia-core` | `0.5.5` | `MPL-2.0` | https://github.com/pdeljanov/Symphonia | `ea00cc4f79b7f6bb` |
| 230 | `symphonia-format-riff` | `0.5.5` | `MPL-2.0` | https://github.com/pdeljanov/Symphonia | `c2d7c3df0e7d94ef` |
| 231 | `symphonia-metadata` | `0.5.5` | `MPL-2.0` | https://github.com/pdeljanov/Symphonia | `36306ff42b9ffe6e` |
| 232 | `syn` | `2.0.119` | `MIT OR Apache-2.0` | https://github.com/dtolnay/syn | `872831b642d1a079` |
| 233 | `syn` | `3.0.9` | `MIT OR Apache-2.0` | https://github.com/dtolnay/syn | `d78c8dee4c7bf0e1` |
| 234 | `termcolor` | `1.4.1` | `Unlicense OR MIT` | https://github.com/BurntSushi/termcolor | `06794f8f6c5c898b` |
| 235 | `thiserror` | `1.0.69` | `MIT OR Apache-2.0` | https://github.com/dtolnay/thiserror | `b6aaf5339b578ea8` |
| 236 | `thiserror` | `2.0.21` | `MIT OR Apache-2.0` | https://github.com/dtolnay/thiserror | `09e52cb86a36cede` |
| 237 | `thiserror-impl` | `1.0.69` | `MIT OR Apache-2.0` | https://github.com/dtolnay/thiserror | `4fee6c4efc90059e` |
| 238 | `thiserror-impl` | `2.0.21` | `MIT OR Apache-2.0` | https://github.com/dtolnay/thiserror | `fe5197923287db20` |
| 239 | `tiny-skia` | `0.11.4` | `BSD-3-Clause` | https://github.com/RazrFalcon/tiny-skia | `83d13394d44dae32` |
| 240 | `tiny-skia-path` | `0.11.4` | `BSD-3-Clause` | https://github.com/RazrFalcon/tiny-skia/tree/master/path | `9c9e7fc0c2e86a30` |
| 241 | `tokio` | `1.53.3` | `MIT` | https://github.com/tokio-rs/tokio | `ce3335fa71841cda` |
| 242 | `toml_datetime` | `1.1.2+spec-1.1.0` | `MIT OR Apache-2.0` | https://github.com/toml-rs/toml | `2b86d767906c6c42` |
| 243 | `toml_edit` | `0.25.17+spec-1.1.0` | `MIT OR Apache-2.0` | https://github.com/toml-rs/toml | `e3641d5bbb5349a7` |
| 244 | `toml_parser` | `1.1.5+spec-1.1.0` | `MIT OR Apache-2.0` | https://github.com/toml-rs/toml | `baa693a8032d7e1c` |
| 245 | `tracing` | `0.1.44` | `MIT` | https://github.com/tokio-rs/tracing | `63e71662fa4b2a2c` |
| 246 | `tracing-core` | `0.1.36` | `MIT` | https://github.com/tokio-rs/tracing | `db97caf9d906fbde` |
| 247 | `ttf-parser` | `0.25.1` | `MIT OR Apache-2.0` | https://github.com/harfbuzz/ttf-parser | `d2df906b07856748` |
| 248 | `unicode-ident` | `1.0.27` | `(MIT OR Apache-2.0) AND Unicode-3.0` | https://github.com/dtolnay/unicode-ident | `a2c754d6c33795a1` |
| 249 | `unicode-segmentation` | `1.13.3` | `MIT OR Apache-2.0` | https://github.com/unicode-rs/unicode-segmentation | `c6f5d3c3b1bf0902` |
| 250 | `unicode-width` | `0.2.2` | `MIT OR Apache-2.0` | https://github.com/unicode-rs/unicode-width | `b4ac048d71ede7ee` |
| 251 | `uuid` | `1.29.2` | `Apache-2.0 OR MIT` | https://github.com/uuid-rs/uuid | `bed99139f7dac9b5` |
| 252 | `vec_map` | `0.8.2` | `MIT/Apache-2.0` | https://github.com/contain-rs/vec-map | `f1bddf1187be692e` |
| 253 | `version_check` | `0.9.5` | `MIT/Apache-2.0` | https://github.com/SergioBenitez/version_check | `0b928f33d975fc6a` |
| 254 | `walkdir` | `2.5.0` | `Unlicense/MIT` | https://github.com/BurntSushi/walkdir | `29790946404f91d9` |
| 255 | `wasip2` | `1.0.4+wasi-0.2.12` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | https://github.com/bytecodealliance/wasi-rs | `b67efb37e106e55c` |
| 256 | `wasm-bindgen` | `0.2.129` | `MIT OR Apache-2.0` | https://github.com/wasm-bindgen/wasm-bindgen | `9bb54f33acc68fd4` |
| 257 | `wasm-bindgen-futures` | `0.4.79` | `MIT OR Apache-2.0` | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/futures | `3cbab34de2d982e9` |
| 258 | `wasm-bindgen-macro` | `0.2.129` | `MIT OR Apache-2.0` | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/macro | `2e29d0c35b16e224` |
| 259 | `wasm-bindgen-macro-support` | `0.2.129` | `MIT OR Apache-2.0` | https://github.com/wasm-bindgen/wasm-bindgen/tree/main/crates/macro-support | `6f501a8bc3719dba` |
| 260 | `wasm-bindgen-shared` | `0.2.129` | `MIT OR Apache-2.0` | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/shared | `23f0c9c52aa7cd7d` |
| 261 | `wayland-backend` | `0.3.17` | `MIT` | https://github.com/smithay/wayland-rs | `38a91b4eaddff87b` |
| 262 | `wayland-client` | `0.31.15` | `MIT` | https://github.com/smithay/wayland-rs | `e3c36a0f861ad76d` |
| 263 | `wayland-csd-frame` | `0.3.0` | `MIT` | https://github.com/rust-windowing/wayland-csd-frame | `625c5029dbd43d25` |
| 264 | `wayland-cursor` | `0.31.14` | `MIT` | https://github.com/smithay/wayland-rs | `4a52d18780be9b13` |
| 265 | `wayland-protocols` | `0.32.13` | `MIT` | https://github.com/smithay/wayland-rs | `23d0c813de3daa2e` |
| 266 | `wayland-protocols-plasma` | `0.3.12` | `MIT` | https://github.com/smithay/wayland-rs | `2b6d8cf1eb2c1c31` |
| 267 | `wayland-protocols-wlr` | `0.3.12` | `MIT` | https://github.com/smithay/wayland-rs | `eb04e52f7836d7c7` |
| 268 | `wayland-scanner` | `0.31.11` | `MIT` | https://github.com/smithay/wayland-rs | `338e30461b3a2b67` |
| 269 | `wayland-sys` | `0.31.11` | `MIT` | https://github.com/smithay/wayland-rs | `d8eab23fefc9e41f` |
| 270 | `web-sys` | `0.3.106` | `MIT OR Apache-2.0` | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/web-sys | `88261b9deccee565` |
| 271 | `web-time` | `1.1.0` | `MIT OR Apache-2.0` | https://github.com/daxpedda/web-time | `5a6580f308b1fad9` |
| 272 | `wgpu` | `25.0.2` | `MIT OR Apache-2.0` | https://github.com/gfx-rs/wgpu | `ec8fb398f119472b` |
| 273 | `wgpu-core` | `25.0.2` | `MIT OR Apache-2.0` | https://github.com/gfx-rs/wgpu | `f7b882196f836851` |
| 274 | `wgpu-core-deps-apple` | `25.0.0` | `MIT OR Apache-2.0` | https://github.com/gfx-rs/wgpu | `cfd488b3239b6b7b` |
| 275 | `wgpu-core-deps-emscripten` | `25.0.0` | `MIT OR Apache-2.0` | https://github.com/gfx-rs/wgpu | `f09ad7aceb3818e5` |
| 276 | `wgpu-core-deps-windows-linux-android` | `25.0.0` | `MIT OR Apache-2.0` | https://github.com/gfx-rs/wgpu | `cba5fb5f7f9c98ba` |
| 277 | `wgpu-hal` | `25.0.2` | `MIT OR Apache-2.0` | https://github.com/gfx-rs/wgpu | `f968767fe4d3d337` |
| 278 | `wgpu-types` | `25.0.0` | `MIT OR Apache-2.0` | https://github.com/gfx-rs/wgpu | `2aa49460c2a8ee8e` |
| 279 | `winapi-util` | `0.1.11` | `Unlicense OR MIT` | https://github.com/BurntSushi/winapi-util | `c2a7b1c03c876122` |
| 280 | `windows` | `0.54.0` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `9252e5725dbed828` |
| 281 | `windows` | `0.58.0` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `dd04d41d93c4992d` |
| 282 | `windows-core` | `0.54.0` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `12661b9c89351d68` |
| 283 | `windows-core` | `0.58.0` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `6ba6d44ec8c2591c` |
| 284 | `windows-implement` | `0.58.0` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `2bbd5b46c938e506` |
| 285 | `windows-interface` | `0.58.0` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `053c4c462dc91d3b` |
| 286 | `windows-link` | `0.2.1` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `f0805222e57f7521` |
| 287 | `windows-result` | `0.1.2` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `5e383302e8ec8515` |
| 288 | `windows-result` | `0.2.0` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `1d1043d8214f7918` |
| 289 | `windows-strings` | `0.1.0` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `4cd9b125c486025d` |
| 290 | `windows-sys` | `0.45.0` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `75283be5efb2831d` |
| 291 | `windows-sys` | `0.52.0` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `282be5f36a8ce781` |
| 292 | `windows-sys` | `0.61.2` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `ae137229bcbd6cdf` |
| 293 | `windows-targets` | `0.42.2` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `8e5180c00cd44c9b` |
| 294 | `windows-targets` | `0.52.6` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `9b724f72796e036a` |
| 295 | `windows_aarch64_gnullvm` | `0.42.2` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `597a5118570b68bc` |
| 296 | `windows_aarch64_gnullvm` | `0.52.6` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `32a4622180e7a0ec` |
| 297 | `windows_aarch64_msvc` | `0.42.2` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `e08e8864a60f06ef` |
| 298 | `windows_aarch64_msvc` | `0.52.6` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `09ec2a7bb152e225` |
| 299 | `windows_i686_gnu` | `0.42.2` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `c61d927d8da41da9` |
| 300 | `windows_i686_gnu` | `0.52.6` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `8e9b5ad5ab802e97` |
| 301 | `windows_i686_gnullvm` | `0.52.6` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `0eee52d38c090b3c` |
| 302 | `windows_i686_msvc` | `0.42.2` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `44d840b6ec649f48` |
| 303 | `windows_i686_msvc` | `0.52.6` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `240948bc05c5e7c6` |
| 304 | `windows_x86_64_gnu` | `0.42.2` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `8de912b8b8feb55c` |
| 305 | `windows_x86_64_gnu` | `0.52.6` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `147a5c80aabfbf0c` |
| 306 | `windows_x86_64_gnullvm` | `0.42.2` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `26d41b46a36d4537` |
| 307 | `windows_x86_64_gnullvm` | `0.52.6` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `24d5b23dc4174126` |
| 308 | `windows_x86_64_msvc` | `0.42.2` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `9aec5da331524158` |
| 309 | `windows_x86_64_msvc` | `0.52.6` | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs | `589f6da84c646204` |
| 310 | `winit` | `0.30.13` | `Apache-2.0` | https://github.com/rust-windowing/winit | `a6755fa58a9f8350` |
| 311 | `winnow` | `1.0.4` | `MIT` | https://github.com/winnow-rs/winnow | `23b97319f7b8343d` |
| 312 | `wit-bindgen` | `0.57.1` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | https://github.com/bytecodealliance/wit-bindgen | `1ebf944e87a7c253` |
| 313 | `x11-dl` | `2.21.0` | `MIT` | https://github.com/AltF02/x11-rs.git | `38735924fedd5314` |
| 314 | `x11rb` | `0.13.2` | `MIT OR Apache-2.0` | https://github.com/psychon/x11rb | `9993aa5be5a26815` |
| 315 | `x11rb-protocol` | `0.13.2` | `MIT OR Apache-2.0` | https://github.com/psychon/x11rb | `ea6fc2961e4ef194` |
| 316 | `xcursor` | `0.3.11` | `MIT` | https://github.com/esposm03/xcursor-rs | `163b33ed8786455e` |
| 317 | `xkbcommon-dl` | `0.4.2` | `MIT` | https://github.com/rust-windowing/xkbcommon-dl | `d039de8032a9a885` |
| 318 | `xkeysym` | `0.2.1` | `MIT OR Apache-2.0 OR Zlib` | https://github.com/notgull/xkeysym | `b9cc00251562a284` |
| 319 | `xml-rs` | `0.8.29` | `MIT` | https://github.com/kornelski/xml-rs | `e450f9b2ed1dff33` |
| 320 | `zerocopy` | `0.8.63` | `BSD-2-Clause OR Apache-2.0 OR MIT` | https://github.com/google/zerocopy | `e5fe1f8f1b06191a` |
| 321 | `zerocopy-derive` | `0.8.63` | `BSD-2-Clause OR Apache-2.0 OR MIT` | https://github.com/google/zerocopy | `863ad3ac83293fb4` |
| 322 | `zlib-rs` | `0.6.8` | `Zlib` | https://github.com/trifectatechfoundation/zlib-rs | `b268e58e7c693d7c` |

---

## 6. Community Attribution Reference & Attorney Review Checklist

- **Original Creators & Community Credits:** See repository root `CREDITS.md`
  and `LEGAL.md` for non-affiliation disclaimers (Obsidian Entertainment, Inc.,
  BioWare / Electronic Arts Inc., Lucasfilm Ltd. / The Walt Disney Company,
  Aspyr Media, Inc.) and KOTOR community attribution (`Lane` / `LaneDibello`).
- **`[ATTORNEY REVIEW NOTE 1 -- FULL LICENSE TEXT BUNDLING]`:** Confirm that
  official binary release archives bundle the full verbatim license texts for
  `MPL-2.0`, `Apache-2.0`, `MIT`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`,
  `Zlib`, `CC0-1.0`, `0BSD`, and `Unicode-3.0`, plus any upstream `NOTICE`
  files shipped inside Apache-2.0 crates (such as `cpal` and `winit`).
- **`[ATTORNEY REVIEW NOTE 2 -- INTERACTIVE NOTICE PLACEMENT]`:** Confirm
  that official prebuilt `redemption.exe` releases surface this notice file
  in the distribution root (`THIRD_PARTY_NOTICES.txt`) and reference it in
  the application About/Legal screen and `--version`/`--license` CLI output.
