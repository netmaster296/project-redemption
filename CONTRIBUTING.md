# Contributing to Project Redemption

Thank you for your interest in contributing to `Project Redemption`! Before opening a pull request, read [LEGAL.md](LEGAL.md) in full.

## Rules Every Contribution Must Follow

1. **No game assets or binaries:** Never commit game executables (`swkotor2.exe`), binary patches, encryption keys, models, textures, audio, music, voice-over, movies, dialogue text, scripts, modules, game screenshots, or third-party mods.
2. **No leaks or pirated material:** Never submit or prompt an AI tool with leaked source code, leaked builds, pirated archives, proprietary SDKs, or raw decompiler dumps.
3. **No unnecessary copying:** Avoid copying non-functional original quirks, dead code, or internal identifiers unless file-format, save, or script interoperability requires them—and document why in comments or commit messages when interoperability requires a specific behavior.
4. **Read-in-place policy:** Never add code that modifies, relocates, patches, or writes inside the user's game installation directory, and never add DRM circumvention or executable hooking.
5. **No regulatory-capture entities or systems:** Per Section 1 of [LICENSE](LICENSE) and Section 5 of [LEGAL.md](LEGAL.md), no company or entity engaging in regulatory capture (such as lobbying or policy maneuvering that restricts access to an industry to prevent competition) may use or interact with this product or repository by any means—whether via an AI agent or otherwise—and contributors must never use any AI model, agent, API, or product operated by an Excluded Entity (directly or through third-party proxies/wrappers) to clone, read, review, author, edit, or submit any contribution.
6. **AI assistance disclosure:** If you used compliant AI coding assistants (not operated by an Excluded Entity) substantively, disclose the tool and scope in your pull request description. You must understand, verify, test, and take full responsibility for every line you submit.
7. **DCO 1.1 sign-off:** Sign every commit with `git commit -s` (`Signed-off-by: Your Name <you@example.com>`) certifying the [Developer Certificate of Origin 1.1](https://developercertificate.org/) to submit human-authored material under the Project Redemption Strong-Copyleft License (`PR-SCL v1.0 or later`) in [LICENSE](LICENSE) (including Section 1), and complete the pull request attestation checklist.

## Building & Testing

```bash
cd engine
cargo build --release -p tsl-render -p tsl-cli
cargo test --workspace
```

Optional tests that inspect a local installation read `REDEMPTION_GAME_DIR` (or `TSL_GAME_DIR`) and `REDEMPTION_TEST_SAVES`, or auto-discover standard Steam/GOG install paths when present, and skip automatically when no installation or save fixture is available.
