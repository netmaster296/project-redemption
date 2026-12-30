# Project Redemption

[![CI](https://github.com/netmaster296/project-redemption/actions/workflows/ci.yml/badge.svg)](https://github.com/netmaster296/project-redemption/actions/workflows/ci.yml)
[![Latest Release](https://img.shields.io/github/v/release/netmaster296/project-redemption?include_prereleases&label=Download)](https://github.com/netmaster296/project-redemption/releases/latest)
[![Website](https://img.shields.io/badge/Website-Project%20Redemption-d4af37)](https://netmaster296.github.io/project-redemption/)
[![Discord](https://img.shields.io/badge/Discord-Join%20Playtest-5865F2)](https://discord.gg/hET7ZSBZgY)
[![YouTube](https://img.shields.io/badge/YouTube-%40ProjectRedemptionGame1-FF0000)](https://www.youtube.com/@ProjectRedemptionGame1)

An independent, source-available, strong-copyleft standalone Rust engine implementation compatible with the data files of *Star Wars: Knights of the Old Republic II — The Sith Lords*.

Copyright (c) 2026 Project Redemption Contributors. Licensed under `PR-SCL v1.0 or later` (see [LICENSE](LICENSE)).

## Downloads (Ready to Play — No Compiling Required)

Want to play right away without installing Rust or compiling from source? Grab the all-in-one prebuilt bundle from **[GitHub Releases](https://github.com/netmaster296/project-redemption/releases/latest)** — it is compiled straight from this repository and is functionally identical to building from source:

| Platform | Download | Contents |
| :--- | :--- | :--- |
| **Windows (x64)** | **[ProjectRedemption-windows-x64.zip](https://github.com/netmaster296/project-redemption/releases/latest/download/ProjectRedemption-windows-x64.zip)** | `redemption.exe`, `redemption-cli.exe`, `redemption-lobby.exe`, the full clean-room `pack/` (Redeemed Combat animations, expansion 3D models & voiced NPC audio), `README_QUICKSTART.txt`, and license files |
| **Checksums** | **[SHA256SUMS.txt](https://github.com/netmaster296/project-redemption/releases/latest/download/SHA256SUMS.txt)** | SHA-256 verification hashes for all release archives |

> **Windows SmartScreen Note:** Because `redemption.exe` is an independent solo-developer preview build without a paid EV/OV signing certificate yet, Windows Defender SmartScreen may show *"Windows protected your PC"* on first launch. You can verify the ZIP against `SHA256SUMS.txt` (`Get-FileHash .\ProjectRedemption-windows-x64.zip -Algorithm SHA256`), build directly from source below, or click **More info → Run anyway**.

### Quickstart (3 Steps)

1. **Install a lawful copy of KOTOR II** (Steam, GOG, or retail disc). *No copyrighted game files are bundled.*
2. **Download and extract [`ProjectRedemption-windows-x64.zip`](https://github.com/netmaster296/project-redemption/releases/latest/download/ProjectRedemption-windows-x64.zip)** anywhere on your PC (keep `redemption.exe` and the `pack/` folder side by side).
   - *Downloaded the source ZIP (`Code -> Download ZIP`) or cloned the repo instead?* Just double-click **`Play_Redemption.bat`** in the main folder — it automatically downloads the official prebuilt `redemption.exe` + `pack/` (or builds from source if Rust is installed) and launches the game!
3. **Double-click `redemption.exe`** — it automatically finds your Steam, GOG, or retail KOTOR II installation across all local drives in place (without modifying your game folder) and boots straight into the Main Menu with sound.
   - If your KOTOR II copy is in a non-standard folder, `redemption.exe` automatically opens a **folder picker** on first launch and remembers your folder for every future launch! (You can also pass `--game "D:\Path\To\KOTOR II"` or set `REDEMPTION_GAME_DIR`.)
   - Press **`F7`** at any time (or open **Options → Mods**) to switch seamlessly between **Classic KOTOR II** and **Redeemed Combat**.
   - Open **Co-op** from the Main Menu to host a LAN/internet session, set a lobby password, or join a friend from the server browser.

> **Early-access / work in progress:** Core standalone subsystems (archive/format readers, resource manager, NWScript VM, walkmesh/pathfinding, rules, combat, dialogue, saves, audio, pure-Rust Bink 1 movies, Pazaak, wgpu renderer, 1-lap Podracer swoop circuits, 9-mission 3D Starfighter space combat, online/LAN co-op lobby browser, built-in SHA-256 auto-updater, native Xbox/PlayStation controller support, and an opt-in real-time combat animation runtime) are implemented and actively playtested. Full start-to-credits polish continues on `main`.

### What Works Today & Mod Compatibility

| Area | Status | Notes |
| :--- | :--- | :--- |
| **Vanilla KOTOR II Campaign** | Early-Access WIP | Boots to Main Menu in ~1.0–1.2s; Prologue, Peragus, Telos, and core modules actively playtested; full start-to-credits edge-case polish ongoing on `main` |
| **TSLRCM / Override / Steam Workshop** | Supported (Read-In-Place) | `tsl-resman` loads your install's `Override/` folder and Steam Workshop overlays without modifying files; the clean-room `pack/` uses safe custom `1800..=9999` 2DA rows designed to coexist with TSLRCM and mods |
| **Classic ↔ Redeemed Combat (`F7`)** | Playable | Ships 100% classic KOTOR II by default; press `F7` live mid-fight to toggle real-time combat (5 polished styles, grenades, superbosses) or pass `--no-redeemed` for strict vanilla |
| **Swoop Racing & Pit Bays** | Playable | Walkable covered alien pit bays (`211tel`, `371nar`, `510ond`) + standalone 60 FPS Podracer circuits with 3-2-1 launch, slipstream drafting, 3-tier hyper-drift, and rival records |
| **3D Starfighter Space Combat** | Playable | 9-mission gauntlet (`--starfighter all`), persistent credits & ship upgrades, third-person & first-person `--cockpit` view |
| **Online & LAN Co-op** | Playable (Preview) | Built-in Server Browser (`Main Menu → Co-op`), optional password (`LOCK`), hot-join (`F8`), guest CharGen, LAN/VPN auto-discovery, UPnP port forwarding, and self-hostable `redemption-lobby` |
| **Controllers, Audio & Auto-Updater** | Playable | Native Xbox & PlayStation DualSense gamepad support (`gilrs` + PS/Xbox glyphs), pure-Rust Bink 1 playback, universal acoustic lip-sync, and built-in SHA-256 GitHub Releases auto-updater |
| **Linux / Steam Deck / Xbox Dev Mode** | Experimental | Linux builds & tests pass in CI (`ubuntu-latest`); see [docs/PHASE_E_PLATFORM_PORTING.md](docs/PHASE_E_PLATFORM_PORTING.md) for WebGPU/WASM and Xbox Dev Mode kits |

## No Game Assets Included — Lawful Copy Required

This repository contains **only standalone Rust source code, WGSL shaders, utility scripts, and original documentation**. It does **not** include any game executable (`swkotor2.exe`), models, textures, audio, music, voice-over, movies, dialogue, scripts, modules, or mods (such as TSLRCM).

To run `Project Redemption`, supply your own lawfully acquired installation of *Star Wars: Knights of the Old Republic II — The Sith Lords* (such as a DRM-free GOG installation or lawful retail/Steam installation). `Project Redemption` reads your installed data files (`chitin.key`, BIFs, `dialog.tlk`, modules, textures, audio, movies) **in place** without opening `swkotor2.exe` or modifying your game folder, and stores user saves and configuration in a separate user data directory.

See [LEGAL.md](LEGAL.md) for our full legal notice, provenance statement, AI-assistance policy, and contributor rules.

## Building

Requires Rust `1.100.0` (`rust-toolchain.toml` pins the toolchain with the upstream LLVM clamp fix):

```bash
cd engine
cargo build --release -p tsl-render -p tsl-cli
```

Binaries are written to `engine/target/release/`:
- `redemption` — standalone viewer and gameplay runtime (`redemption --help`)
- `redemption-cli` — command-line archive, format, audio, movie, and save inspector (`redemption-cli --help`)

## Running

Point `Project Redemption` at your game installation via `--game DIR` or `REDEMPTION_GAME_DIR` (or `TSL_GAME_DIR`), or let it auto-discover your Steam/GOG KOTOR II install:

```bash
# Launch directly into the Main Menu with sound (bare executable default)
./engine/target/release/redemption

# Or launch with explicit flags / CLI verifier
./engine/target/release/redemption --game "/path/to/KOTOR II" --gui mainmenu --sound
./engine/target/release/redemption-cli --game "/path/to/KOTOR II" verify
```

### Opt-In Redeemed Combat

`Project Redemption` ships 100% classic KOTOR II by default. If you install the companion clean-room **Redeemed Combat** pack into `pack/redeemed_anim.toml` (beside `redemption.exe` or in `%LOCALAPPDATA%\ProjectRedemption\pack\` / `~/.local/share/project-redemption/pack/`), you can toggle **Redeemed Combat** ON or OFF at any time:
- **Main Menu → Options → Mods → Redeemed Combat** (persists outside the game install in `mods.ini`)
- **In-Game Pause Menu → Options → Mods → Redeemed Combat** (switches live mid-session without restarting)
- **`F7` hotkey** during live gameplay (switches seamlessly between Redeemed Action and Classic KOTOR II combat)
- **`--arena` shorthand** (`./engine/target/release/redemption --arena`) to jump straight into the Dantooine (`601dan`) combat arena with Redeemed Combat active

Pass `--no-redeemed` to force strict vanilla mode without loading any pack.

Saves default to a separate user data folder (`%LOCALAPPDATA%\ProjectRedemption\saves` on Windows, `~/.local/share/project-redemption/saves` on Linux/macOS) or any folder passed via `--saves DIR` / `REDEMPTION_SAVES_DIR`.

## Non-Affiliation

`Project Redemption` is an independent fan project developed on a non-commercial, community basis. Lucasfilm Ltd., The Walt Disney Company, Obsidian Entertainment, Inc., BioWare (Electronic Arts Inc.), and Aspyr Media, Inc. do not affiliate with, sponsor, authorize, or endorse this project. *Star Wars*, *Knights of the Old Republic*, and *The Sith Lords* are trademarks of their respective owners and are used in plain text solely to describe compatibility.

## License & Contributing

Licensed under the **Project Redemption Strong-Copyleft License (`PR-SCL v1.0 or later`)** — a custom, source-available, strong-copyleft and network-copyleft license (not GNU AGPL-3.0 and not OSI-approved) that guarantees broad community software freedom (including downstream commercial use under copyleft) while permanently prohibiting any company or entity engaging in regulatory capture—whether via an AI agent or any other means—from using or interacting with this project. See [LICENSE](LICENSE), [LEGAL.md](LEGAL.md), [CREDITS.md](CREDITS.md), and [CONTRIBUTING.md](CONTRIBUTING.md).

### Quick License & Provenance FAQ
- **Can I download, play, stream, or mod Project Redemption for myself?** Yes. Individual players, modders, streamers, and independent/community developers who are not Excluded Entities have broad strong-copyleft rights to run, study, modify, and share the code.
- **Why isn't `PR-SCL v1.0` called "open-source"?** Because [LICENSE](LICENSE) Section 1 excludes entities engaging in corporate regulatory capture (and their Excluded Systems), which makes it **source-available, strong-copyleft** rather than OSI-approved Open Source.
- **What about AI assistance & provenance?** See [LEGAL.md](LEGAL.md) Sections 3–5: the engine is *not* represented as clean-room (it uses black-box observation, public Aurora/Odyssey specs, and private reverse-engineering on lawful copies, with zero retail assets or decompiled dumps in git), while the companion `pack/` is clean-room. Substantive AI coding assistance is transparently disclosed alongside human architecture, verification, and testing—and contributors must use only compliant tools and never input leaked code or game assets.
