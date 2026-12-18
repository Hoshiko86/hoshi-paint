# 0014. Release and distribution: free source and nightlies, paid signed builds

- Status: Accepted (owner, 2026-12-02); slice 1 shipped (license gate, #426,
  PR #430); slice 2 shipped (unsigned tag-driven release workflow,
  `.github/workflows/release.yml`, PR #440, 2026-12-08)
- Date: 2026-12-02
- Deciders: owner (approve), Claude (architect)
- Related: ADR 0006 (Slint under GPL-3.0), #13 (release gate), #12 (performance
  budgets), `LICENSE`, `THIRD_PARTY_NOTICES.md`, `scripts/package_source.py`,
  `docs/PARITY.md` (Settings → Updates)

*Not legal advice. The owner should confirm the licensing and trademark points
with a lawyer before selling builds.*

## Context

- **License:** Hoshi Paint is `GPL-3.0-only` (ADR 0006), using Slint under its
  GPL option. Dependencies and assets include MIT/Apache-2.0 crates, Lucide
  icons (ISC / Feather MIT) and planned OFL/Apache/UFL fonts.
- **Today's builds:** CI publishes unsigned **debug** builds per OS
  (`desktop-<os>` artifacts) with the license and a corresponding-source
  archive (`scripts/package_source.py`). There are no installers, no signing
  and no release process (#13), and a full transitive license inventory is
  still an open release gate (`apps/desktop/README.md`).
- **Owner goal (2026-12-02):** charge for compiled versions while staying open
  source, alongside GitHub Sponsors.
- **What GPL-3.0 allows:** selling binaries at any price, provided every buyer
  can get the corresponding source under the GPL. Buyers may redistribute or
  rebuild it freely, so a paid build sells **convenience and trust** (signed
  installers, store delivery, updates, supporting the developer), not
  exclusivity. Krita (free download, paid on Steam and the Windows Store)
  follows this model.
- **Known constraint:** Apple's Mac App Store terms have historically been
  treated as incompatible with GPLv3 (VLC was withdrawn over this in 2011).
  Developer ID signing with notarization and direct distribution has no such
  conflict.

## Decision

**1. Three channels.**

| Channel | What | Price |
| --- | --- | --- |
| **Source** | The GitHub repository, tagged release source archives | Free |
| **Nightly** | Unsigned CI builds from `main`, labelled "nightly, unsigned" | Free |
| **Official** | Signed, optimized release builds and installers for Windows and macOS (Linux too, below) | Paid (owner sets the price) |

Linux official builds go to **Flathub** as a free Flatpak with a donation or
Sponsors link, which suits that ecosystem. An AppImage is attached to each
release.

**2. Official builds per OS.**
- **Windows:** a signed installer (MSIX, and an `.exe` installer if needed)
  sold through a storefront that handles payments and VAT, and listed in the
  **Microsoft Store** as a paid app. Signing via a code-signing service or
  certificate held in a protected CI environment.
- **macOS:** a universal (Apple Silicon + Intel) app, **Developer ID signed
  and notarized**, in a DMG sold through the same storefront. **No Mac App
  Store** listing while it remains GPL-3.0-only.
- **Linux:** Flatpak on Flathub plus an AppImage (see 1).

**3. GPL compliance in every official build.** Each installer contains
`LICENSE`, `THIRD_PARTY_NOTICES.md` and the license texts, and links to the
exact tagged source archive. Each release also publishes that archive (with
locked dependencies) and checksums. The license inventory gate (slice 1) must
pass before a release ships.

**4. Name and logo are the protected asset.** "Hoshi Paint" and its icon
identify official builds. A `TRADEMARKS.md` policy says:
- modified or redistributed builds must use a different name and icon;
- personal builds from unmodified source are fine;
- packaging for distributions is allowed with permission.

Registering the trademark is the owner's choice (it costs a filing fee); the
policy works as a statement either way.

**5. Copyright stays simple.** The project stays `GPL-3.0-only`. External
contributions use the **Developer Certificate of Origin** (`Signed-off-by`),
not a CLA. A CLA (or keeping all copyright with the owner) is only needed if
relicensing (for example to a commercial or App Store–compatible license) is
ever wanted. That would be a later owner decision, and it gets harder with
every outside contribution.

**6. Release engineering.**
- Version from `Cargo.toml` and a `vX.Y.Z` git tag. A release workflow on the
  tag builds `--release` for all three OSes, runs the test suites, and
  produces installers, the source archive and checksums as a draft GitHub
  release.
- Signing secrets live in a GitHub **environment with required reviewers**
  (the owner approves each signing run). Pull requests never see them.
- Release notes come from merged PR titles plus a hand-written summary.

**7. Updates later.** An opt-in "check for updates" (Settings → Updates
parity) reads a small version file from the release host. It sends no
personal data, and store builds update through their stores.

**8. Wording.** Public text says "free and open source; official signed builds
support development", never "always free" for binaries.

## Alternatives considered

- **Source-available or closed builds:** would require relicensing (only
  possible while the owner holds all copyright) and gives up GPL. Not wanted
  now.
- **Mac App Store:** blocked by the GPLv3 terms conflict above.
- **Donations only:** keeps everything free, but the signed builds are what
  people will pay for, and Sponsors stays available in parallel.

## Consequences

- Anyone can still build Hoshi for free. Revenue depends on convenience and
  goodwill, which is normal for GPL apps.
- The owner needs: an Apple Developer Program membership (about $99/year), a
  Windows code-signing option or Microsoft Store developer account (check
  current fees), a storefront account with tax setup, and optionally a
  trademark filing.
- #13's packaging and license-inventory items are carried out through this
  ADR's slices.

## Slices (filed as each prerequisite is ready)

1. **License inventory gate:** `cargo deny` (licenses, bans, sources) and a
   generated third-party license file in CI, plus `TRADEMARKS.md`, the DCO
   note in `CONTRIBUTING.md`, and the README wording.
2. **Release workflow, unsigned:** tag → release builds, source archive,
   checksums, AppImage, as a draft GitHub release. Nightlies are relabelled.
3. **macOS:** universal build, Developer ID signing and notarization, DMG.
   Needs the owner's Apple account and secrets.
4. **Windows:** MSIX and installer signing, then the Microsoft Store listing.
   Needs the owner's signing or Store account.
5. **Linux:** Flathub manifest and submission.
6. **Update check** (opt-in), per section 7.
