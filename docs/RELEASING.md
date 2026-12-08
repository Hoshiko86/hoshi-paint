# Releasing

[ADR 0014](adr/0014-release-distribution.md) decides the channels. This page
covers slice 2, the **unsigned** release workflow
(`.github/workflows/release.yml`). Signing (macOS, Windows), installers and
Flathub come in later slices.

## Cutting a release

1. Set the version in the root `Cargo.toml` (`[workspace.package] version`) in
   a normal pull request, and merge it.
2. Wait for CI on that `main` commit to pass.
3. Tag that commit and push the tag:

   ```sh
   git tag v0.1.0 <commit>
   git push origin v0.1.0
   ```

4. The workflow checks that:
   - the tag matches the workspace version;
   - the commit is on `main`;
   - CI passed on that commit;
   - the license inventory is current.

   Then it builds and creates a **draft** GitHub release. A tag pushed
   while that commit's CI is still running fails the check with a clear
   error. Re-run the workflow once CI is green.
5. Open the draft under Releases, edit the notes (generated from merged PRs;
   add a short summary), and publish it.

## What a release contains

| File | Contents |
| --- | --- |
| `hoshi-paint-<version>-linux-x86_64.zip` | Optimized `hoshi-desktop`, `LICENSE`, `THIRD_PARTY_NOTICES.md`, `TRADEMARKS.md`, `licenses/`, `Cargo.lock`, `SOURCE.md` |
| `hoshi-paint-<version>-windows-x86_64.zip` | The same, with `hoshi-desktop.exe` |
| `hoshi-paint-<version>-macos-arm64.zip` | The same, for Apple Silicon (a universal build comes with signing, slice 3) |
| `hoshi-paint-<version>-source.zip` | The tagged source with every locked dependency (`scripts/package_source.py`) |
| `SHA256SUMS.txt` | Checksums of the zips |

The builds are **unsigned**:
- Windows SmartScreen and macOS Gatekeeper will warn before the first run. On
  macOS, right-click the app and choose **Open**.
- Per ADR 0014, signed builds are the paid channel.

## Trying it without a release

Run **Release (unsigned)** from the Actions tab (`workflow_dispatch`) on any
branch. It builds every OS and the source archive as workflow artifacts
(`release-*`, kept 14 days), and skips the tag checks and the draft release.

## Not yet included

- AppImage and Flatpak (ADR 0014 slice 5).
- Universal macOS build, signing and notarization (slice 3).
- Windows installer, signing and the Microsoft Store (slice 4).
- Relabelling the per-PR CI downloads (`desktop-<os>`, debug) as nightlies.
