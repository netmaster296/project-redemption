# Project Redemption

[![CI](https://github.com/netmaster296/project-redemption/actions/workflows/ci.yml/badge.svg)](https://github.com/netmaster296/project-redemption/actions/workflows/ci.yml)
[![Latest Release](https://img.shields.io/github/v/release/netmaster296/project-redemption?include_prereleases&label=Download)](https://github.com/netmaster296/project-redemption/releases/latest)

An independent, source-available, strong-copyleft standalone Rust engine implementation compatible with the data files of *Star Wars: Knights of the Old Republic II — The Sith Lords*.

Copyright (c) 2026 Project Redemption Contributors. Licensed under `PR-SCL v1.0 or later` (see [LICENSE](LICENSE)).

## Downloads (Ready to Play — No Compiling Required)

Want to play right away without installing Rust or compiling from source? Grab the all-in-one prebuilt bundle from **[GitHub Releases](https://github.com/netmaster296/project-redemption/releases/latest)** — it is compiled straight from this repository and is functionally identical to building from source:

| Platform | Download | Contents |
| :--- | :--- | :--- |
| **Windows (x64)** | **[ProjectRedemption-windows-x64.zip](https://github.com/netmaster296/project-redemption/releases/latest/download/ProjectRedemption-windows-x64.zip)** | `redemption.exe`, `redemption-cli.exe`, `redemption-lobby.exe`, the full clean-room `pack/` (Redeemed Combat animations, expansion 3D models & voiced NPC audio), `README_QUICKSTART.txt`, and license files |
| **Checksums** | **[SHA256SUMS.txt](https://github.com/netmaster296/project-redemption/releases/latest/download/SHA256SUMS.txt)** | SHA-256 verification hashes for all release archives |

### Quickstart (3 Steps)

1. **Install a lawful copy of KOTOR II** (Steam, GOG, or retail disc). *No copyrighted game files are bundled.*
2. **Download and extract [`ProjectRedemption-windows-x64.zip`](https://github.com/netmaster296/project-redemption/releases/latest/download/ProjectRedemption-windows-x64.zip)** anywhere on your PC (keep `redemption.exe` and the `pack/` folder side by side).
   - *Downloaded the source ZIP (`Code -> Download ZIP`) or cloned the repo instead?* Just double-click **`Play_Redemption.bat`** in the main folder — it automatically downloads the official prebuilt `redemption.exe` + `pack/` (or builds from source if Rust is installed) and launches the game!
3. **Double-click `redemption.exe`** — it automatically finds your Steam, GOG, or retail KOTOR II installation across all local drives in place (without modifying your game folder) and boots straight into the Main Menu with sound.
   - If your KOTOR II copy is in a non-standard folder, `redemption.exe` automatically opens a **folder picker** on first launch and remembers your folder for every future launch! (You can also pass `--game "D:\Path\To\KOTOR II"` or set `REDEMPTION_GAME_DIR`.)
   - Press **`F7`** at any time (or open **Options → Mods**) to switch seamlessly between **Classic KOTOR II** and **Redeemed Combat**.
   - Open **Co-op** from the Main Menu to host a LAN/internet session, set a lobby password, or join a friend from the server browser.

> **Early-access / work in progress:** Core standalone subsystems (archive/format readers, resource manager, NWScript VM, walkmesh/pathfinding, rules, combat, dialogue, saves, audio, pure-Rust Bink 1 movies, Pazaak, wgpu renderer, 1-lap Podracer swoop circuits, Starfighter space combat, online/LAN co-op lobby browser, and an opt-in real-time combat animation runtime) are implemented and actively playtested. Full start-to-credits polish continues on `main`.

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
