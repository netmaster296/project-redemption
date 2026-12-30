# Project Redemption — Press & Creator Fact Sheet

## Quick Facts

| Field | Details |
| :--- | :--- |
| **Project Name** | **Project Redemption** |
| **Category** | Independent, standalone Rust + `wgpu` game engine compatible with *Star Wars: Knights of the Old Republic II — The Sith Lords* (2004) data files |
| **Developer** | Jack Thomas Mann, Jr. (`netmaster296`) — Solo developer |
| **Current Stage** | Early-Access Work in Progress (Windows x64 prebuilt preview; Linux builds tested in CI) |
| **Price / Monetization** | **100% Free & Non-Commercial** (no Patreon, donations, crowdfunding, or paid tiers) |
| **License** | Project Redemption Strong-Copyleft License (`PR-SCL v1.0 or later`) — source-available, strong-copyleft, network-copyleft |
| **Landing Page** | [https://netmaster296.github.io/project-redemption/](https://netmaster296.github.io/project-redemption/) |
| **Repository & Download** | [https://github.com/netmaster296/project-redemption](https://github.com/netmaster296/project-redemption) |
| **Discord Community** | [https://discord.gg/hET7ZSBZgY](https://discord.gg/hET7ZSBZgY) |
| **YouTube Channel** | [https://www.youtube.com/@ProjectRedemptionGame1](https://www.youtube.com/@ProjectRedemptionGame1) |
| **Announcement Trailer** | *(Pending final upload — link inserted prior to outreach)* |
| **Media & Screenshots** | *(Pending capture — clean 1080p/1440p screenshots without official logos)* |
| **Press & Creator Contact** | `netmaster296@gmail.com` |

---

## One-Paragraph Pitch

**Project Redemption** is an independent, standalone Rust engine implementation compatible with the data files of *Star Wars: Knights of the Old Republic II — The Sith Lords*. Requiring a player's own lawfully acquired Steam, GOG, or retail copy (with zero copyrighted game files bundled), it reads files in place without touching `swkotor2.exe` or modifying the install folder, boots to the Main Menu in roughly 1.0–1.2 seconds on a modern `wgpu` renderer, and ships **100% classic KOTOR II** by default—while adding live **`F7` real-time Redeemed Combat**, **online/LAN co-op** with a built-in server browser and hot-join, rebuilt **60 FPS Podracer swoop circuits** with walkable alien pit bays, **9-mission 3D Starfighter space combat** (with third-person and first-person cockpit views), native Xbox/PlayStation controller support, and a built-in SHA-256 auto-updater.

---

## Key Highlights (Verified in Codebase)

- **Bring Your Own Copy — Zero Assets Bundled:** Auto-detects Steam, GOG, and retail installs across local drives (`C:`–`H:`) or via folder picker; reads `chitin.key`, BIFs, `dialog.tlk`, modules, textures, audio, and Bink 1 movies in place while keeping saves/config separate in `%LOCALAPPDATA%\ProjectRedemption\`.
- **~1-Second Startup & Modern Renderer:** Written in Rust + `wgpu` with single-pass O(N) BIF indexing, parallel multi-core DX12 pipeline compilation, an NWScript VM, walkmesh/pathfinding, pure-Rust Bink 1 video decoding, and universal acoustic lip-sync.
- **100% Classic by Default + Live `F7` Redeemed Combat:** Press `F7` at any moment—even mid-fight—to toggle between classic turn-based KOTOR II and the opt-in clean-room **Redeemed Combat** pack (5 polished combat styles, grenades, custom animations, expansion models, and voiced superboss encounters).
- **Online & LAN Co-op:** Built-in Server Browser (`Main Menu → Co-op`), optional password protection, live hot-join (`F8`), automatic UPnP router forwarding, guest character creation, and P2P hosting.
- **Swoop Racing & 3D Starfighter Combat:** Covered alien swoop pit-stop bays (`211tel`, `371nar`, `510ond`), 60 FPS Podracer circuits with slipstream drafting and 3-tier hyper-drift, plus a 9-mission 3D Starfighter combat gauntlet with ship upgrades and cockpit view.
- **TSLRCM & Mod Awareness:** Reads your install's `Override/` folder and Steam Workshop overlays in place; the companion clean-room `pack/` uses safe custom `1800..=9999` 2DA rows.
- **Zero-Compiling Windows Preview + Auto-Updater:** Extract `ProjectRedemption-windows-x64.zip` and double-click `redemption.exe` (SHA-256 verified auto-updates built in).

---

## Legal, Non-Affiliation & Provenance Summary

- **Non-Affiliation:** Project Redemption is an independent, non-commercial fan project. It is **not** a "remake" or "remaster," and is not affiliated with, sponsored by, authorized by, or endorsed by Lucasfilm Ltd., The Walt Disney Company, Obsidian Entertainment, Inc., BioWare (Electronic Arts Inc.), or Aspyr Media, Inc.
- **Provenance & AI Transparency:** Full provenance and AI-assisted development disclosures are published in [`LEGAL.md`](../LEGAL.md). The engine is built from black-box observation, publicly documented Aurora/Odyssey file specs, and private reverse-engineering on lawful copies (no decompiled dumps or retail assets in the repo), while the companion `pack/` is clean-room.

---

## Asset & Coverage Guidelines for Press/Creators

- Please describe Project Redemption as an **"independent standalone Rust engine compatible with KOTOR II data files"** (not a remake/remaster).
- No official *Star Wars* or *KOTOR II* logos or box art are used in official Project Redemption branding.
- Happy to hop on Discord or host a live 15-minute co-op playtest session for creators or reporters covering the project.
