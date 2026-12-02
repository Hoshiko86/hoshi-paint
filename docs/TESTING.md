# Test strategy

One runner, `cargo xtask`, drives every check, locally and in CI. CI only calls
`cargo xtask test <suite>`. It never lists individual tests, so a test added in
the right place is picked up without editing a workflow.

```sh
cargo xtask test full      # everything CI runs on Linux
cargo xtask test unit      # fast inner loop
cargo xtask test smoke panels_smoke cursor_smoke   # selected native smokes
cargo xtask list           # the smoke table
```

## Suites

| Suite | Runs | When |
| --- | --- | --- |
| `lint` | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` | PRs touching Rust, all OSes |
| `unit [PKG..]` | every crate's unit, integration and doc tests, or the named packages'; cargo-nextest when installed (one process per test, JUnit under CI), else `cargo test` | affected packages, all OSes |
| `scripts` | `python3 -m unittest discover -s scripts` | PRs touching `scripts/` |
| `smoke [NAME..]` | builds the desktop binary and examples, then runs every native smoke in [`xtask/src/smoke.rs`](../xtask/src/smoke.rs), or only the named ones | PRs touching the desktop app, all OSes |
| `full` | `lint` + `unit` + `scripts` + `smoke` | before pushing |
| `changed [BASE]` | `lint`, then only what the diff since `BASE` (default `origin/main`) needs | while iterating |
| `ci-plan [BASE\|all]` | prints that selection as GitHub step outputs | CI `plan` job |
| `coverage` | instrumented tests of `hoshi-core`, `hoshi-controller` and `hoshi-desktop`; fails below a floor | PRs touching core, controller or desktop (Linux) |

The lint suite runs `cargo xtask licenses --check` to verify every registry
crate in `Cargo.lock` across all targets against the GPL-3.0-compatible
allowlist and detect a stale `licenses/RUST_CRATES.md`. After updating locked
dependencies, run `cargo xtask licenses` to regenerate the inventory from the
locked registry manifests. The inventory preserves Cargo's original license
strings, including legacy slash-separated alternatives.

### Selective runs (`changed`)

[`xtask/src/changed.rs`](../xtask/src/changed.rs) maps each changed path
(committed since the merge-base, uncommitted, or untracked) to work:

| Changed | Runs |
| --- | --- |
| `crates/hoshi-core/` | core, controller and desktop tests, plus smoke |
| `crates/hoshi-controller/` | controller and desktop tests, plus smoke |
| `apps/desktop/` | desktop tests, plus smoke |
| `scripts/` | `scripts` (`check_x11_cursor.py` also runs desktop tests and smoke) |
| `docs/`, top-level `*.md`, licences | nothing beyond `lint` |
| manifests, `Cargo.lock`, toolchain, `.cargo/`, `.config/`, `.github/workflows/`, `xtask/`, anything unknown | everything |

The package dependency table is checked against each `Cargo.toml` by a unit
test, so a new path dependency cannot be skipped silently.

CI uses the same selection. Its `plan` job runs `cargo xtask ci-plan
origin/<base>` and the other jobs run only what it lists: a docs-only pull
request builds nothing, a desktop change runs coverage, and a core change runs
everything downstream of core. Pushes to `main` and manual runs use `ci-plan
all`, so `main` always gets the full suites on all three OSes. When nothing
needs building, the `core` job is skipped whole, so a docs-only pull request
asks for no Windows or macOS runner.

GitHub sometimes cancels a job it couldn't give a runner ("not acquired by
Runner of type hosted", usually macOS arm64 under capacity constraints).
`ci-requeue.yml` re-runs such jobs automatically, at most twice per CI run; a
real failure is never re-run.

### Platforms

Native smokes run under Xvfb (and a private D-Bus session for the portal) on
Linux, and directly in the runner's desktop session on Windows and macOS.
Linux-only smokes say why in the table (`linux_only`) and print that reason
when skipped:

- `portal_smoke`: the xdg-desktop-portal screen picker exists only on Linux.
- `cursor_smoke`: reads the cursor image through X11.

### Manual check for floating panel ownership

On Windows and macOS, launch the desktop app and float each panel. Confirm
that it stays above the main window when the main window has focus, minimizes
and restores with the main window, and has no separate taskbar or Dock entry.
Drag each panel by the title or free area of its header. Resize from each edge
and corner and verify the panel respects its minimum width and height.
Confirm typing works in the Colors Hex field and when renaming a layer in Layers.
With a second monitor connected, drag the floating panel onto it and confirm
that it continues to behave as an owned window. The automated
`panel_owner_smoke` checks the native ownership link.

On Windows and macOS, drag an owned panel to within 10 screen units of a
canvas-area edge, then pull it away past the snap distance. Repeat with
another visible floating panel as the target, and resize an edge into a
snap while checking the opposite edge stays in place. Snap a panel to the
bottom-right, then move and resize the main window. Its anchored edges
should follow the canvas area. An unanchored panel should keep its offset
from the canvas origin as space permits. Repeat across monitors with
different scale factors. The native smoke snaps History to the right edge
with a drag and checks its position after moving the main window.

Zoom out until the image is smaller than the viewport. Place a floating panel
entirely over the gray pasteboard and move the pointer away. It should stay
opaque. Move it over the image edge and verify that it fades after 150 ms.
Hover, move or resize the panel to make it opaque again. On Windows and macOS,
click the panel and move the pointer away while the panel keeps keyboard focus.
It should fade again. Pan or zoom the image under and away from a stationary
panel and verify that the opacity follows the overlap. With no document open,
the panel should stay opaque. The native smoke reads the operating system's
alpha while History overlaps the image and again after moving it off the image.

On Linux (X11 and Wayland), float each panel and confirm it stays inside the
main window, moves by its header, resizes from each edge and corner, and comes
to the front when moved. Repeat the fading checks. `tests/in_window_panels.rs`
covers the in-window rules headlessly.

## Test layers

Put each test in the lowest layer that can observe the behavior.

| Layer | Where | Proves | Tools |
| --- | --- | --- | --- |
| Core unit | `crates/hoshi-core/src/**` `#[cfg(test)]` | private invariants: tiles, masks, memory budget, codecs | `cargo test` |
| Core API | `crates/hoshi-core/tests/*.rs` | document behavior through the public API: atomic edits, one history entry per action, preview isolation, file round-trips | `cargo test` |
| Controller | `crates/hoshi-controller/tests/*.rs` | tool and gesture policy, viewport math, colors, without UI | `cargo test` |
| Adapter interaction | `apps/desktop/tests/*.rs` | real Slint UI on the headless software renderer: synthetic pointer, key and focus events, rendered pixels, focus and modal rules | `i-slint-backend-testing` |
| Native smoke | `apps/desktop/examples/*_smoke.rs` | the real winit window, OS event loop, D-Bus portal and cursor; saves snapshots | `cargo xtask test smoke` (Xvfb on Linux) |
| Reference | fixtures under `crates/*/tests/fixtures/` | output matches a pinned reference (blend modes vs Paint.NET 5.2, [BLEND_REFERENCE.md](BLEND_REFERENCE.md)) | `cargo test` |

Each crate builds its integration tests as **one** test binary:
`tests/main.rs` declares every `tests/<area>.rs` file as a module
(`autotests = false`). Rust links every test binary statically against all its
dependencies, so one binary per file meant dozens of full copies of Slint and
the codecs. When you add a test file, add `mod <area>;` to `tests/main.rs`;
`cargo test -p xtask` fails otherwise. Run one area with
`cargo test -p <crate> --test integration <area>::`.

Rules:

- **Behavior, not implementation.** Assert what a user or caller can observe:
  pixels, history entries, returned errors, emitted models. Don't assert
  private field values or exact intermediate coordinates.
- **Every bug fix starts with a failing test.** Record the failure message in
  the PR.
- **Every edit command covers four things:** the success result, one history
  entry, exact undo/redo, and a failure that leaves the document unchanged.
- **Previews:** assert that committed pixels are unchanged before commit, and
  that the committed result equals the last preview.
- **Determinism:** no sleeps for correctness, no wall-clock or random input
  without a fixed seed, and no network. Native smokes may wait on Slint timers
  to let layout settle.
- **Never** `#[ignore]` or delete a test to get green (AGENTS.md).

## Adding a native smoke

1. Write `apps/desktop/examples/<name>_smoke.rs` with a `pub fn
   main()`. It must exit by itself, panic on failure, and read snapshot paths
   from environment variables. Add `mod <name>_smoke;` and its match arm to
   `examples/smoke.rs`: all smokes are subcommands of that one binary, so
   Slint is linked once (`cargo run -p hoshi-desktop --example smoke --
   <name>_smoke`).
2. Add one entry to `SMOKES` in `xtask/src/smoke.rs` with its purpose, screen
   size, snapshot variables and display scales. `cargo xtask test smoke`
   refuses to run while an example is missing from the table.
3. Snapshots land in `target/smoke/`; CI uploads them as the
   `smoke-snapshots-<os>` artifact.

Each smoke is killed after 300 s. The suite runs every selected smoke and then
lists all failures, rather than stopping at the first.

## Coverage

`cargo xtask test coverage` instruments the tests of the domain crates and
desktop adapter with cargo-llvm-cov and writes `target/coverage/lcov.info` and
`target/coverage/html/`. CI uploads both and prints the summary on the run
page. Each crate has a line-coverage floor in
[`xtask/src/coverage.rs`](../xtask/src/coverage.rs), set to the measured
baseline rounded down (with a two-point margin for the desktop). Raise a floor
when coverage rises. Never lower one to get green: add tests instead.

Baselines are CI's measurement of each crate's own tests: core and controller
from the `coverage` job after #183 (2026-11-16), desktop from the job on #215
(2026-11-17). CI is the reference: a local run can differ by a fraction of a
percent.

| Crate | Lines | Floor | Weakest files |
| --- | --- | --- | --- |
| `hoshi-core` | 97.41% (4,860) | 96% | `rendering/paint.rs` 92.3%, `history.rs` 93.1%, `canvas.rs` 94.9%, `lib.rs` 95.1% |
| `hoshi-controller` | 97.34% (2,029) | 97% | `named_colors.rs` 87.0%, `viewport.rs` 90.5%, `bounds.rs` 93.3%, `palette.rs` 93.4% |
| `hoshi-desktop` | 84.89% (5,465) | 82% | `screen_pick.rs` 15.9%, `error_text.rs` 47.4%, `color_library.rs` 70.2%, `documents.rs` 77.0% |

Native-only code is carried by smoke, which is why the desktop floor has a
2-point margin.

## Local prerequisites

- Rust from `rust-toolchain.toml` (installed by `rustup` on first use).
- Optional: `cargo install --locked cargo-nextest --version 0.9.151`.
- Coverage: `rustup component add llvm-tools-preview` and
  `cargo install --locked cargo-llvm-cov --version 0.9.1`.
- Linux smoke: `xvfb`, `dbus`, `libxkbcommon-x11-0`, `libxfixes3`,
  `libfontconfig-dev` (Debian/Ubuntu package names), plus `python3` for the
  cursor check and `scripts` suite.
