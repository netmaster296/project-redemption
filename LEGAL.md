# Legal Notice, Provenance, and Contributor Policy — `Project Redemption`

## 1. Independent Project & Non-Affiliation

`Project Redemption` is an independent, community-developed, source-available, strong-copyleft standalone Rust engine compatible with original *Star Wars: Knights of the Old Republic II — The Sith Lords* data files. The maintainers develop this fan project on a non-commercial basis, while `PR-SCL v1.0 or later` itself permits downstream commercial use by Authorized Licensees subject to its copyleft terms and Section 1.

Lucasfilm Ltd., The Walt Disney Company, Obsidian Entertainment, Inc., BioWare (Electronic Arts Inc.), and Aspyr Media, Inc. do not affiliate with, sponsor, authorize, or endorse `Project Redemption`. Their respective owners hold all rights in *Star Wars*, *Knights of the Old Republic*, *The Sith Lords*, and related marks. This project uses those names solely in plain text to describe file-format and gameplay compatibility.

## 2. No Game Assets Included — Lawful Copy Required

**This repository contains only standalone Rust source code, WGSL shaders, utility scripts, and original project documentation.** It does not include, distribute, or link to any game executable (`swkotor2.exe`), binary patches, encryption keys, DRM-removal tools, models, textures, audio, music, voice-over, movies, dialogue text, scripts, modules, game screenshots, or third-party mods (such as TSLRCM).

To run `Project Redemption`, you must supply your own lawfully acquired *Star Wars: Knights of the Old Republic II — The Sith Lords* installation and data files.

- **Read-in-place data access:** `Project Redemption` reads your installed game data files (`chitin.key`, BIF archives, `dialog.tlk`, modules, textures, audio, and movies) where they reside without opening `swkotor2.exe` and without modifying, relocating, or extracting game files. User configuration and save data live in a separate user data directory. It never circumvents DRM or authentication systems.
- **External showcase media:** Gameplay trailers, short clips, and screenshots published on external platforms (such as YouTube, ModDB, Discord, X, or GitHub Releases/Discussions) are captured from a maintainer's lawfully owned installation strictly for interoperability demonstration, technical documentation, and commentary under nominative/fair use. Retail game screenshots, footage, and audio are never committed to this git repository or bundled inside release downloads.
- **No piracy or leaks:** Never link to, request, or submit unauthorized copies, pirated archives, leaked source code, leaked builds, or proprietary SDKs in issues, discussions, or pull requests. Maintainers will promptly remove prohibited material and purge it from this repository where practicable.

## 3. Provenance Statement

Maintainers do **not** represent `Project Redemption` as a "clean-room" implementation.

- Developers built the engine's behavior, file-format parsers, rendering pipeline, and simulation rules from black-box observation, publicly documented Aurora/Odyssey file-format specifications, and private reverse-engineering analysis on lawfully acquired copies to achieve interoperability with users' legally owned game files.
- This public repository holds only standalone Rust source code, WGSL shaders, utility scripts, and original documentation—no decompiled C or assembly dumps, Ghidra databases, runtime DLL injectors, binary patches, publisher executables, or game assets.
- Contributors must avoid copying non-functional original quirks, dead code, or internal identifiers unless file-format, save, or script interoperability requires them, and must document compatibility reasons in comments or commit messages when they do.
- **DRM, EULA, and jurisdictional notice:** This standalone engine reads game data files directly without opening or hooking `swkotor2.exe` or circumventing DRM. Avoiding DRM does not override copyright law or storefront and publisher EULAs. Each contributor must comply with applicable copyright, interoperability, and contract laws in that contributor's jurisdiction.

## 4. AI-Assisted Development Policy & Authorship

Transparency protects contributors and downstream users:

1. **Disclosure:** AI coding assistants helped generate substantial portions of `Project Redemption`, alongside human architecture, selection, integration, testing, and editing.
2. **Human authorship & license scope:** Under U.S. copyright law and comparable regimes, unedited machine-generated material lacking sufficient human authorship may not qualify for copyright protection. `Project Redemption` asserts copyright—and copyleft obligations attach—only to copyrightable human-authored expression (including human-written code, creative modifications, and original selection, coordination, and arrangement). Licensing this repository does not warrant that every line qualifies for independent copyright protection.
3. **Contribution standard:** Contributors using AI tools must understand, verify, test, and assume responsibility for every submitted line, and must disclose substantive AI assistance in the pull request description.
4. **Prohibited prompt inputs:** Contributors must never feed leaked source code, leaked builds, pirated copies, raw decompiler dumps, game assets, or license-incompatible third-party code into any AI tool used for this project.

## 5. Anti-Regulatory-Capture Prohibition

**Section 1 of [LICENSE](LICENSE) (`PR-SCL v1.0`)** establishes a legally binding, non-removable, non-severable exclusion of any company or entity engaging in regulatory capture (behavior such as lobbying, licensing gatekeeping, or policy maneuvering that restricts access to an industry for the purpose of preventing competition) as a core condition precedent to every right granted in this project. This prohibition applies regardless of the manner of use—whether via an AI agent or by any other means. Both as a binding license boundary and as repository governance policy:

1. **No use, access, or data mining by Excluded Entities:** Any Excluded Entity (any company, corporation, trade group, affiliate, subsidiary, contractor, agent, data broker, or automated crawler engaging in, funding, or directing Regulatory Capture as defined in `LICENSE` Section 1.1) receives zero license or permission to run, deploy, use, access, scrape, crawl, download, copy, index, harvest, mine, benchmark, evaluate, or ingest any part of this product or repository—whether through an AI agent, human personnel, or any other means—including source code, binaries, documentation, commit history, issues, discussions, pull requests, or metadata. To the fullest extent permitted by applicable law (including Article 4(3) of EU Directive 2019/790 on Copyright in the Digital Single Market and comparable opt-out regimes), the copyright holders expressly reserve all rights against reproduction, extraction, scraping, or text and data mining by any Excluded Entity or Excluded System.
2. **No interaction via Excluded Systems:** No person, organization, or automated agent may use any Excluded System—any AI model, coding assistant, autonomous agent, software tool, API, SDK, browser/CLI extension, or third-party cloud host/proxy/wrapper backed by models or services of an Excluded Entity—to interact with this GitHub repository or Covered Work in any way. Prohibited interactions include cloning, downloading, fetching, scraping, querying, analyzing, opening or commenting on issues or discussions, reviewing code, or authoring, editing, or submitting commits or pull requests.
3. **Zero-tolerance contribution & repository enforcement:** Any Section 1 violation triggers immediate, permanent termination with zero cure period under `PR-SCL v1.0` Section 12.2. Any commit, pull request, issue, discussion, or other contribution submitted by or on behalf of an Excluded Entity, or authored, edited, assisted, or submitted using an Excluded System, violates both `LICENSE` and project policy; maintainers will reject and close violating submissions without review and may block violating accounts or automated agents from this repository.

## 6. License, Credits & Contributor Attestations

- **License:** Copyright (c) 2026 Project Redemption Contributors. `Project Redemption` licenses its copyrightable human-authored code under the **Project Redemption Strong-Copyleft License (`PR-SCL v1.0 or later`)** (see [LICENSE](LICENSE), including Section 16.1). `PR-SCL v1.0` is a custom, source-available, strong-copyleft and network-copyleft license (not GNU AGPL-3.0 and not OSI-approved) that guarantees broad copyleft freedom for the community while permanently excluding companies and entities engaging in regulatory capture (whether acting through AI agents or any other means) in Section 1. This license covers only this project's own code and grants no rights in *Star Wars: Knights of the Old Republic II — The Sith Lords*, its executable, or its assets. Maintainers provide this software "AS IS" without warranty under `PR-SCL v1.0` Sections 14–15.
- **Third-party crates & credits:** Third-party Rust dependencies remain under their respective upstream open-source licenses (all verified compatible with `PR-SCL v1.0 or later` via Section 8's dependency carve-out; unmodified `MPL-2.0` dependencies such as `symphonia` are combined under `MPL-2.0` §3.3 and remain governed by and available under `MPL-2.0` as standalone upstream files). See [CREDITS.md](CREDITS.md) for community attributions.
- **Developer Certificate of Origin (DCO 1.1):** Every commit must include a `Signed-off-by:` trailer certifying [DCO 1.1](https://developercertificate.org/) for human-authored material; for this repository, "the open source license indicated in the file" in DCO 1.1 refers to the Project Redemption Strong-Copyleft License (`PR-SCL v1.0 or later`) indicated in the repository root [LICENSE](LICENSE) and crate manifests, including Section 1.
- **Project Pull Request Attestation:** In addition to DCO 1.1, every pull request must confirm in the PR checklist (see [CONTRIBUTING.md](CONTRIBUTING.md)) that:
  1. For all human-authored portions, the contributor created the code (or obtained it under a compatible license) and holds the right to submit it under `PR-SCL v1.0 or later` ([LICENSE](LICENSE), including Section 1);
  2. Neither the contributor nor any party directing or funding the submission is an Excluded Entity engaging in regulatory capture, and for all AI-assisted portions, the contributor directed, verified, tested, and assumes responsibility for the submission, disclosed substantive AI use in the pull request, and used no Excluded Systems (products, agents, APIs, or models operated by an Excluded Entity, per `LICENSE` Section 1 and Section 5 above);
  3. The submission uses no leaked source code, leaked builds, pirated copies, proprietary SDKs, or unauthorized third-party code, and complies with this project's Provenance Policy and applicable law; and
  4. No conflicting NDA or employment restriction bars this submission.

## 7. Rights Holder Inquiries & Contact

We respect the original creators' and current rights holders' intellectual property and designed `Project Redemption` to require—never substitute for—a lawful purchase.

If you are a rights holder and believe any file in this repository includes protected expression or assets, email `netmaster296@gmail.com` with specific file paths and details so we can review and address your concern promptly.

*This document states project policy and transparency information only; it does not provide legal advice.*
