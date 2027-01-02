# Project Redemption Contributor License Agreement (CLA)

> ============================================================================
> DRAFT FOR IP ATTORNEY REVIEW -- NOT YET ACTIVE
> ============================================================================
> This document is an unexecuted legal draft prepared for review by qualified
> intellectual-property and software-licensing counsel prior to the Wave 7.5
> 3-tier repository split (`project-redemption` / `pr-engine-foundation` /
> openly releasable Tier 3 KOTOR II modded experience). Do NOT treat this
> draft as active, binding, or legally vetted until reviewed, finalized, and
> formally adopted by the Maintainer. External pull requests remain frozen
> until an attorney-reviewed CLA is activated.

**Agreement Version:** `1.0-draft (Pre-Wave-7.5 Attorney Review Copy)`
**Maintainer / Beneficiary:** Jack Thomas Mann, Jr. ("Maintainer"), Sole Author
and Maintainer of Project Redemption (`netmaster296@gmail.com`)
**Covered Public Repository:** `project-redemption` (Tier 1 KOTOR II
Replication Core, governed publicly under `PR-SCL v1.0 or later`, plus any
openly releasable Tier 3 KOTOR II mod/content repository adopting this CLA)

---

## 1. Purpose and Refined 3-Tier Open-Core Context

Thank you for your interest in contributing to `Project Redemption`. To clarify
the intellectual property rights granted with Contributions from any person or
entity ("You"), You must read and accept this Contributor License Agreement
("Agreement") before submitting any Contribution to the public
`project-redemption` repository.

Under Project Redemption's refined 3-tier architecture (separating the open
KOTOR II core and openly releasable KOTOR II modded experience from Jack's
private reusable cross-project engine foundation):

1. **Tier 1 (Public Copyleft Classic Core -- `PR-SCL v1.0 or later`):** The
   public `project-redemption` repository contains the standalone Classic
   KOTOR II replication engine (`tsl-*` crates) and five neutral public Rust
   extension traits (`CombatExtension`, `UiOverlayExtension`,
   `EnvAssetExtension`, `HotReloadHook`, `SimExtension`), licensed to
   Authorized Licensees under the Project Redemption Strong-Copyleft License
   (`PR-SCL v1.0 or later`, root `LICENSE`).
2. **Tier 2 (Private Reusable Cross-Project Engine Foundation -- `All Rights Reserved`):**
   The private `pr-engine-foundation` repository contains strictly
   game-agnostic, reusable engine systems developed by the Maintainer for use
   across multiple future commercial and non-commercial game projects
   (`pr-action-combat-core`, `pr-anim-ik-cloth`, `pr-radial-ui`,
   `pr-damage-numbers`, `pr-hot-reload`, `pr-flight-racing-sim`, `pr-coop-net`
   + `redemption-lobby`, and `pr-thought-cabinet` -- 8 canonical Tier 2
   reusable crates), governed exclusively by `LICENSE-PROPRIETARY`
   (`0` `tsl-*` dependencies, `0` KOTOR/Star Wars/Odyssey literals, `0` Tier 3
   content coupling).
3. **Tier 3 (Openly Releasable KOTOR II Modded Experience & Clean-Room `pack/`):**
   KOTOR II-specific modded campaigns, quests, factions, Undivided/Cycles/
   Chiasmic narrative arcs (`pr-redemption-*` crates), KOTOR II glue adapters,
   and original clean-room `pack/` PBR/VO assets are cleanly decoupled from
   private Tier 2 source so the Maintainer can release the full modded Project
   Redemption experience openly to the community (both the open Tier 3 KOTOR II
   mod/content layer and official prebuilt `redemption.exe` community releases)
   WITHOUT exposing or copyleft-tainting private Tier 2 reusable engine source.

This Agreement protects both the community and the Maintainer: **every
Contribution accepted into the public `project-redemption` repository remains
openly available in Tier 1 under `PR-SCL v1.0 or later`**, while granting the
Maintainer the inbound copyright and patent rights necessary to dual-license
and statically or dynamically link contributed Tier 1 core code (and open Tier
3 contributions, where applicable) with private proprietary Tier 2 engine
foundation components in official prebuilt releases.

---

## 2. Definitions

- **"Maintainer"** means Jack Thomas Mann, Jr., together with any designated
  legal entity, successor, or assignee expressly authorized by Jack Thomas
  Mann, Jr. to maintain the public `project-redemption` repository and
  distribute official Project Redemption releases.
- **"You" (or "Your")** means the copyright owner or legal entity authorized
  by the copyright owner that is entering into this Agreement with the
  Maintainer. For legal entities, the entity making a Contribution and all
  other entities that control, are controlled by, or are under common control
  with that entity are considered to be a single Contributor.
- **"Contribution"** means any original work of authorship -- including source
  code, WGSL shaders, build manifests, tests, utility scripts, documentation,
  or modifications/additions to an existing work -- that is intentionally
  submitted by You to the Maintainer for inclusion in, or documentation of,
  any Project Redemption public repository, pull request, patch, issue, or
  discussion.
- **"Excluded Entity"**, **"Excluded System"**, and **"Regulatory Capture"**
  have the exact meanings set forth in Section 1.1 of the Project Redemption
  Strong-Copyleft License (`PR-SCL v1.0`, repository root `LICENSE`), which
  definitions are incorporated herein by reference verbatim.
- **"Authorized Licensee"** has the exact meaning set forth in Section 2.3 of
  `PR-SCL v1.0` (any natural person, legal entity, or organization that is NOT
  an Excluded Entity and acts strictly in compliance with `PR-SCL v1.0`
  Section 1 without using any Excluded System).

---

## 3. Mandatory Section 1 Anti-Regulatory-Capture Condition Precedent

Preserving Section 1 of `PR-SCL v1.0` (`LICENSE`) is a foundational,
non-negotiable condition of this Agreement and of the Covered Project:

1. **Contributor Eligibility Warranty:** You represent and warrant that
   neither You nor any employer, client, affiliate, sponsor, or third party
   directing, funding, or benefiting from Your Contribution is an **Excluded
   Entity** engaging in Regulatory Capture.
2. **Prohibition on Excluded Systems:** You represent and warrant that You did
   not use any **Excluded System** (including any AI model, coding assistant,
   autonomous agent, crawler, API, SDK, IDE plugin, CLI tool, cloud proxy, or
   multi-model wrapper owned, operated, trained, or branded by an Excluded
   Entity) to clone, read, analyze, review, author, edit, refactor, test, or
   submit Your Contribution.
3. **Maintainer Anti-Capture Covenant (Outbound Floor):** In exercising any
   dual-licensing, sublicensing, or proprietary-linking rights granted under
   Sections 4 and 5 below, the Maintainer covenants that the Maintainer shall
   NOT knowingly grant any copyright, patent, access, or distribution license
   in Your Contribution to any Excluded Entity or for use with any Excluded
   System, and shall preserve an anti-regulatory-capture / Excluded Entity /
   TDM opt-out reservation of rights across public Tier 1 (`PR-SCL v1.0 or
   later`), openly releasable Tier 3 KOTOR II releases, and private Tier 2
   (`LICENSE-PROPRIETARY`) components.

> `[ATTORNEY REVIEW NOTE 1: Confirm whether Section 3.3 creates an enforceable
> covenant vs. condition subsequent on the Maintainer's inbound license, and
> verify clean harmonizing language so Section 3.3 never clouds title for
> compliant community or official prebuilt releases.]`

---

## 4. Grant of Copyright License (Inbound Dual-License & Outbound Commitment)

1. **Retention of Ownership:** You retain copyright ownership of Your original
   human-authored Contribution. Nothing in this Agreement assigns title to
   Your copyright to the Maintainer.
2. **Inbound Grant to Maintainer:** Subject to the terms and conditions of
   this Agreement (including Section 3), You hereby grant to the Maintainer
   and to compliant recipients of software distributed by the Maintainer a
   perpetual, worldwide, non-exclusive, no-charge, royalty-free, irrevocable
   copyright license to reproduce, prepare derivative works of, publicly
   display, publicly perform, sublicense, and distribute Your Contributions
   and such derivative works in Source Form or Object Form. Without limiting
   the foregoing, this grant expressly authorizes the Maintainer to:
   (a) publish, distribute, and maintain Your Contribution in the public Tier
       1 `project-redemption` repository (and open Tier 3 repository, if
       contributed there) under `PR-SCL v1.0 or later` (with Section 1
       intact); AND
   (b) dual-license, compile, statically or dynamically link, package, and
       distribute Your Contribution together with private proprietary Tier 2
       (`pr-engine-foundation`) Object Form and openly releasable Tier 3
       KOTOR II modded modules/`pack/` in official prebuilt Project Redemption
       releases under Maintainer-designated release terms (strictly subject to
       Section 3.3), without triggering copyleft disclosure of private Tier 2
       reusable engine source code.
3. **Outbound Tier 1 Openness Commitment:** The Maintainer commits that every
   Contribution merged into the public Tier 1 `project-redemption` repository
   will remain publicly available in Tier 1 Source Form under `PR-SCL v1.0 or
   later` (with Section 1 intact), and that no prior `PR-SCL v1.0` grant on
   published Tier 1 commits will be revoked as to compliant Authorized
   Licensees.

---

## 5. Grant of Patent License

Subject to the terms and conditions of this Agreement (including Section 3),
You hereby grant to the Maintainer and to compliant recipients of software
distributed by the Maintainer a perpetual, worldwide, non-exclusive,
no-charge, royalty-free, irrevocable (except as stated in this section) patent
license to make, have made, use, offer to sell, sell, import, and otherwise
transfer Your Contribution -- alone or in combination with the public Tier 1
repository, openly releasable Tier 3 KOTOR II modded releases, or official
prebuilt Tier 1+2+3 Project Redemption releases -- where such license applies
only to those patent claims licensable by You that are necessarily infringed
by Your Contribution(s) alone or by combination of Your Contribution(s) with
the Work to which such Contribution(s) was submitted.

**Defensive Patent Retaliation:** If any entity institutes patent litigation
(including a cross-claim or counterclaim in a lawsuit) against You or any
other entity alleging that Your Contribution, or the Work to which You have
contributed, constitutes direct or contributory patent infringement, then any
patent licenses granted to that entity under this Agreement for that
Contribution or Work shall terminate as of the date such litigation is filed.

---

## 6. Provenance, DCO 1.1 Integration, AI Policy, and Representations

By submitting a Contribution, You represent and warrant that:

1. **Legal Authority:** You are legally entitled to grant the copyright and
   patent licenses in Sections 4 and 5. If Your employer(s) or client(s) hold
   rights to intellectual property You create that includes Your Contribution,
   You represent that You have received written permission to make
   Contributions on behalf of that employer/client, that Your employer/client
   has waived such rights for Your Contributions, or that Your employer/client
   has executed a separate Corporate CLA with the Maintainer.
2. **DCO 1.1 Provenance Sign-Off:** Every commit in Your Contribution carries
   a valid `Signed-off-by: Name <email>` trailer certifying the Developer
   Certificate of Origin 1.1 (`https://developercertificate.org/`), and You
   acknowledge that for this repository "the open source license indicated in
   the file" refers to `PR-SCL v1.0 or later` (root `LICENSE`, including
   Section 1), supplemented by this Agreement.
3. **Originality and Third-Party Material:** Each Contribution is Your
   original creation, except to the extent You clearly identify in the pull
   request and source comments any third-party work included in the submission
   together with its exact upstream license (which must be permissive and
   compatible with both `PR-SCL v1.0` Section 8 and official prebuilt
   releases).
4. **Strict Clean-Input & Interoperability Rules (`LEGAL.md` Sec. 2-3):** Your
   Contribution contains ZERO retail game executables (`swkotor2.exe`), binary
   patches, encryption keys, DRM-circumvention code, executable hooks, retail
   models/textures/audio/dialogue/modules, third-party mods, leaked source
   code, leaked builds, pirated archives, proprietary SDKs, or raw decompiler
   dumps, and strictly preserves Project Redemption's read-in-place policy.
5. **Compliant AI-Assisted Development Disclosure (`LEGAL.md` Sec. 4):**
   - If You used any compliant (non-Excluded) AI coding assistant
     substantively in preparing Your Contribution, You MUST disclose the tool
     and scope in the pull request description.
   - You have personally directed, understood, verified, tested, and assumed
     full responsibility for every submitted line, and You did not prompt any
     AI tool with prohibited inputs (leaked code, game assets, decompiler
     dumps, or license-incompatible code).
   - You acknowledge that under U.S. copyright law and comparable regimes,
     copyright ownership and license grants attach to copyrightable
     human-authored expression (including human-written code, creative edits,
     and original selection, coordination, and arrangement).
6. **No Conflicting Restrictions:** No non-disclosure agreement (NDA),
   employment contract, university IP policy, or third-party obligation
   conflicts with Your grants under this Agreement.

---

## 7. No Obligation to Merge, No Support Duty, and "AS IS" Disclaimer

1. **No Obligation:** The Maintainer is under no obligation to accept, merge,
   use, or distribute any Contribution.
2. **No Support Required:** You are not expected to provide support for Your
   Contributions, except to the extent You choose to do so voluntarily.
3. **AS-IS Disclaimer:** UNLESS REQUIRED BY APPLICABLE LAW OR AGREED TO IN
   WRITING, AND EXCEPT FOR THE EXPRESS REPRESENTATIONS AND WARRANTIES IN
   SECTIONS 3 AND 6, YOU PROVIDE YOUR CONTRIBUTIONS ON AN "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, EITHER EXPRESS OR IMPLIED,
   INCLUDING, WITHOUT LIMITATION, ANY WARRANTIES OR CONDITIONS OF TITLE,
   NON-INFRINGEMENT, MERCHANTABILITY, OR FITNESS FOR A PARTICULAR PURPOSE.

---

## 8. Notice of Changed Facts, Governing Law, and Severability

1. **Duty to Notify:** You agree to notify the Maintainer promptly in writing
   (`netmaster296@gmail.com`) of any facts or circumstances of which You
   become aware that would make any representation in this Agreement
   inaccurate in any respect.
2. **Governing Law & Venue (`[ATTORNEY REVIEW PLACEHOLDER]`):** This Agreement
   shall be governed by and construed in accordance with the laws of
   `[STATE/JURISDICTION TO BE SPECIFIED BY COUNSEL]`, without regard to its
   conflict-of-laws principles.
3. **Subordinate Severability:** Subject strictly to Section 3 (which shall
   not be severed to grant rights to any Excluded Entity or Excluded System),
   if any provision of this Agreement is held invalid or unenforceable, the
   remaining provisions shall remain in full force and effect.

---

## 9. Attorney Review Checklist (Pre-Activation Items)

Before activating this CLA in `project-redemption/CLA.md` and unfreezing
external pull requests, IP counsel should review and finalize:

- `[ ]` **Jurisdiction & Governing Law:** Insert Maintainer's preferred state
  governing law and dispute venue in Section 8.2.
- `[ ]` **Individual vs. Corporate Split:** Confirm whether to keep a single
  unified ICLA/CCLA document or separate `ICLA.md` and `CCLA.md` schedules
  (including designated employee list mechanics for corporate contributors).
- `[ ]` **Tier 1/Tier 3 Openness vs. Tier 2 Non-Taint:** Confirm Section 4.2(b)
  cleanly permits linking CLA-covered Tier 1 / open Tier 3 contributions with
  private Tier 2 (`pr-engine-foundation`) Object Form in official prebuilt
  community releases without copyleft-tainting private Tier 2 source code.
- `[ ]` **Section 3.3 Covenant Drafting:** Confirm the anti-capture outbound
  covenant in Section 3.3 interacts cleanly with `PR-SCL v1.0` Section 1 and
  `LICENSE-PROPRIETARY` without clouding title.
- `[ ]` **Age of Majority / Electronic Execution:** Confirm electronic PR-bot
  signature clickwrap enforceability (recording full name, GitHub handle,
  email, timestamp, and CLA SHA-256) and minimum age rules for individuals.
- `[ ]` **AI-Assisted Contribution Warranty:** Confirm Section 6.5 adequately
  addresses current USCO / judicial guidance on human authorship and
  derivative copyrightability.

---

## 10. Electronic Execution Template (INACTIVE DRAFT -- DO NOT SIGN YET)

```text
[DRAFT TEMPLATE -- DO NOT EXECUTE UNTIL FINALIZED BY COUNSEL]

Contributor Type   : [ ] Individual   [ ] Corporate / Legal Entity
Full Legal Name    : ____________________________________________
GitHub Username    : ____________________________________________
Email Address      : ____________________________________________
Entity Name (if Corporate): _____________________________________
Authorized Signer Title   : _____________________________________
CLA Draft SHA-256  : <computed upon final adoption>
Date (UTC)         : YYYY-MM-DD

Attestation: By commenting "I have read the Project Redemption CLA (v1.0) and
agree to its terms, including Section 3 (PR-SCL v1.0 Section 1 compliance) and
DCO 1.1 provenance." on an authorized pull request, I electronically execute
this Agreement.
```
