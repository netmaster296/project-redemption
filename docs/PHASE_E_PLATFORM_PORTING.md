# Project Redemption — Phase E Platform Porting Guide (#13)

Project Redemption is built in modular Rust + `wgpu` specifically so its standalone Rust core and renderer can target modern platforms without distributing any proprietary Star Wars / KOTOR II / SWG assets.

---

## 1. Web Browser (`wasm32-unknown-unknown` + WebGPU) — `#13a`

### What Works Today
- **Pure-Rust Core Verified on `wasm32-unknown-unknown`:** `tsl-formats` (KEY/BIF, ERF/MOD/SAV, GFF, 2DA, MDL, TPC, SWG `.tre`/IFF), `tsl-combat`, `tsl-rules`, `tsl-nwscript`, `tsl-dialogue`, `tsl-walkmesh`, and the dedicated **`tsl-web`** WebAssembly crate all compile cleanly to `wasm32-unknown-unknown`!
- **Zero-Hosted-Asset Browser Shell (`platform/web/`):**
  - Uses the browser **File System Access API (`window.showDirectoryPicker()`)** so users select their own read-only local KOTOR II install directory inside Chrome or Edge—not a single proprietary byte is hosted on any server.
  - Streams `chitin.key` and `.2da` tables straight into `tsl_web.wasm` linear memory and drives a live 60 FPS **WebGPU (`navigator.gpu`)** canvas preview.

### Build & Run Locally
```powershell
rustup target add wasm32-unknown-unknown
.\platform\web\build_web.ps1
python -m http.server 8080 --directory platform\web
# Open http://localhost:8080 in Chrome/Edge 113+
```

### Remaining Roadmap for Full Browser Campaign Play
1. Async OPFS / File System Access virtual file bridge replacing `std::fs` inside `tsl-resman` & `tsl-sim`.
2. WebAudio worklet audio backend for `tsl-audio`.
3. WebSocket / WebRTC data-channel relay bridge for browser-to-desktop Co-op sessions.

---

## 2. Xbox Series X|S (Dev Mode — DirectX 12 + Controller) — `#13b`

### What Works Today
- **Native DirectX 12 Backend:** `wgpu` defaults to `wgpu::Backends::DX12` on Windows/Xbox (`--dx12` / `--xbox-dev` flags force DX12 and enable console-friendly presentation).
- **Full Gamepad Integration:** Both the core RPG + Redeemed Combat (`gilrs` Xbox/PlayStation controller layer) AND Phase D's **NASCAR Swoop Racing** + **3D Jedi Starfighter Space Combat** now run natively on Xbox controllers:
  - **Swoop Racing:** Left Stick steer, `RT` throttle, `LT` brake, `A` afterburner boost, `Start` exit.
  - **Jedi Starfighter:** Left Stick pitch/yaw, `RT` twin lasers, `LT` proton torpedo, `LB`/`RB` barrel roll, `A` Force Reflex, `B` Force Shield, `Y` Force Shockwave, `Start` exit.
- **MSIX Dev Mode Packaging Kit (`platform/xbox/`):**
  - `AppxManifest.xml` targets `Windows.Xbox` (`x64`) with `removableStorage` enabled so players plug in a USB drive containing their own legal KOTOR II game folder (`--game E:\KOTOR2`).
  - Run `.\platform\xbox\package_xbox_devmode.ps1` to stage & package `ProjectRedemption_XboxDevMode_x64.msix`, then upload via the **Xbox Device Portal** (`https://<xbox-ip>:11443`).

---

## 3. PlayStation 5 — `#13c` (Legal / Source-Available Boundary)

A public, source-available GitHub project licensed under `PR-SCL v1.0` **cannot** ship PlayStation 5 binaries or SDK bindings:
- Sony requires a proprietary NDA, licensed PS5 devkit hardware, and closed `AGC` graphics / `libSce*` platform libraries that are incompatible with public `wgpu` source distribution and cannot be committed or redistributed publicly.
- PlayStation DualSense controllers **are** natively supported on Windows PC via `gilrs` (with authentic PlayStation button glyphs already included in `--gui padhelp:ps`).
