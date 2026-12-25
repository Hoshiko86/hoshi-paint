# AGENTS.md — rules for coding agents (Codex)

You are the implementer. Architecture is decided elsewhere (see `CLAUDE.md`,
`docs/ARCHITECTURE.md`). Do the task you were given, in the files you were
given, and stop.

## 0. Scope (most important rule)

- Touch **only the files named in the task**. `Cargo.toml`/`Cargo.lock` edits
  are allowed only when the task says to add a dependency.
- If the task can't be done without editing another file, **stop and report**
  which file and why. Do not "fix it while you're there".
- No drive-by refactors, renames, reformatting of untouched code, or new
  public APIs the task did not ask for.
- Keep public signatures stable unless the task explicitly changes them.

## Privacy

Refer to the repository owner only as "the owner" or `@Hoshiko86` in code,
docs, commit messages, PR text and comments. Never write a personal name or a
personal email address. Commit with the GitHub noreply address.

## Environment

The Codex Cloud environment's setup script is `bash scripts/setup-codex.sh`.
It installs the pinned toolchain and CI test tools and runs `cargo fetch
--locked`, so builds and tests work without network access during a task. If a
build reports a missing crate or toolchain, the cache is stale: say so in the
report (the owner resets the environment cache) instead of working around it.

The same task can also run in GitHub Actions: the owner comments
`/codex-implement` on the issue (`.github/workflows/agent-implement.yml`),
and that run opens the `codex/N-…` pull request. The rules here apply to both.

## 1. Workspace layout and ownership

Dependencies point inward only: `apps/desktop` → `hoshi-controller` → `hoshi-core`.

| Crate / path | Owns | Must NOT depend on |
|---|---|---|
| `crates/hoshi-core` | Document, layers, pixels (`pixels.rs`), geometry, shape rasterizing (`rendering/`), resampling, history + disk store, `.hoshi` format (`project.rs`), memory budget | Slint, controller, OS/dialog/filesystem-picker APIs, UI text |
| `crates/hoshi-controller` | Tools, gestures, viewport, logical-coordinate input, color parsing, palettes, named colors, preview image | Slint, platform crates, `std::fs` dialogs |
| `apps/desktop/src` | Slint adapter: `lib.rs` wiring, `workspace.rs` tabs, `documents.rs` open/save flow, `files.rs` codecs + atomic save, `colors.rs`/`color_library.rs` panels, `screen_pick.rs` OS pickers, `localization.rs` | — (outermost layer) |
| `apps/desktop/ui/*.slint` | Presentation only. Colors/sizes come from `theme.slint`; text from `localization.slint` | Editing policy |

- Editing policy lives in core/controller, never in Slint callbacks.
- Platform `cfg(target_os)` code only in the desktop's narrow adapters:
  `screen_pick.rs`, `panel_windows/`, and the small platform branches already
  in `documents.rs` and `error_text.rs` (or a new adapter module the task
  names). Never in core or controller.

## 2. Rust guardrails

**Errors**
- Library crates (`hoshi-core`, `hoshi-controller`): typed error enums with
  `thiserror`. Variants carry data (paths, sizes, source errors via `#[source]`/
  `#[from]`), not pre-formatted `String`s.
- **No new `Result<_, String>`** and no `.map_err(|e| e.to_string())`. Convert
  to text only at the UI boundary (status bar / dialog).
- **No user-facing text in Rust source, in any crate** (core, controller *or*
  the desktop adapter). Error enums carry kind and data; their `Display` is
  short lowercase developer text for logs, with no advice to the user.
- User copy lives in one catalog file per area and locale (ADR 0019):
  `apps/desktop/i18n/en-US/<area>.json` **and** `apps/desktop/i18n/es-ES/<area>.json`,
  with a translator note in `apps/desktop/i18n/context/<area>.json`. Every key
  is listed in `apps/desktop/src/localization/keys/<area>.rs` (`REQUIRED_KEYS`
  in `localization.rs` is built from those lists). Slint reads an area's text
  from its global in `apps/desktop/ui/text/<area>.slint` where the area has
  one; other keys stay on `Translations` (`ui/localization.slint`). The
  adapter maps each error variant to a key where it is shown (`error_text.rs`).
- `cargo test -p xtask` fails on a string literal that reads like English
  prose (a capitalized word, then a lowercase word) in non-test Rust source
  (`xtask/src/english.rs`). Developer-only text is lowercase; legal notices
  are the only allowlisted exception. In `apps/desktop/ui/*.slint`
  the rule is stricter: any literal with two consecutive letters fails unless
  allowlisted (product name, channel symbols); use the text globals
  (`Translations` or the area's `ui/text/<area>.slint` global).
- Don't add English strings. If a task seems to need one, add the catalog
  key instead.

**Panics**
- No `.unwrap()`, `.expect()`, `panic!`, `unreachable!`, `todo!` or raw slice
  indexing that can go out of bounds in non-test code. Use `?`, `let … else`,
  `.get()`, or restructure so the invariant is held by a type.
- If you believe an invariant truly can't fail, encode it (pass the value in,
  use an enum variant that carries it) instead of `.expect()`.
- Tests (`#[cfg(test)]`, `tests/`, `examples/`) may unwrap.

**Ownership**
- No `.clone()` to silence the borrow checker. Borrow (`&T`, `&mut T`), split
  borrows, `std::mem::take`/`replace`, or return references. A clone is OK only
  for `Copy`-cheap types, `Rc`/`slint::Weak` handles captured by callbacks, or
  when an owned value is genuinely required — say so in a comment if non-obvious.
- **No `Arc<Mutex<T>>` / `Arc<RwLock<T>>`** for new state. The app is
  single-threaded UI: use owned state + `&mut`. For background work use
  `std::sync::mpsc` channels or `slint::invoke_from_event_loop`.
- Don't add new `Rc<RefCell<…>>`. The existing `SharedController`
  (`Rc<RefCell<Workspace>>`) is legacy: keep `borrow_mut()` scopes short, never
  hold a borrow across a call that may re-enter a Slint callback.
- No `unsafe` outside `screen_pick.rs` and `panel_windows/native_*.rs` (native window ownership, ADR 0008). Every `unsafe` block gets a `// SAFETY:` comment.

**Types**
- Make invalid states unrepresentable: enums over `i32`/`bool` mode flags,
  newtypes for coordinates/dimensions, private fields with validating constructors.
- Keep `hoshi-core` deterministic: no clocks, threads, or global mutable state
  added in new code.

**Atomicity**
- If the task touches saving/loading (`files.rs`, `project.rs`, `documents.rs`),
  history/undo (`history.rs`, `history_store.rs`), palettes or settings
  persistence, first read the Atomicity and ACID bullets in
  `docs/ARCHITECTURE.md` and follow them: a failed edit or write leaves the
  prior valid state; one user edit = one history entry; files are replaced via
  temp file + sync + rename, never written in place.

**Style**
- Functions ≤ ~60 lines, files ≤ ~600 lines for new code. Prefer a new focused
  module over growing `lib.rs`.
- Doc-comment every new `pub` item with its invariant/contract (one line is fine).
- Tests: behavioral, at public API boundaries. Don't assert pixel coordinates of
  UI layout or literal theme colors.

## 3. Verification (required before you finish)

Run from the repo root, all must pass:

```sh
cargo xtask test lint   # fmt --check + clippy -D warnings
cargo xtask test unit   # cargo test --workspace --locked
```

Native smokes (`cargo xtask test smoke`) run in CI on Linux, Windows and
macOS for every change to `apps/desktop` or a crate it depends on, and a PR
can't merge until they pass. The Codex sandbox usually can't open an X server:
if you touched `apps/desktop`, try smoke once; if the X server won't start,
don't retry or work around it, and write "smoke: CI" in the report. This holds
even when an issue's "Done when" lists smoke. Where tests go and what they
must assert: `docs/TESTING.md`. A new `examples/*_smoke.rs` needs an entry in
`xtask/src/smoke.rs` and a `mod` line plus match arm in
`apps/desktop/examples/smoke.rs`. Each crate's integration tests build as one binary, so a
new `tests/<area>.rs` also needs `mod <area>;` in that crate's `tests/main.rs`
(count it as part of the same change, not an extra file).

Coverage floors live only in `xtask/src/coverage.rs`, and CI's `coverage`
job enforces them. If you changed `hoshi-core`, `hoshi-controller` or
`apps/desktop` and `cargo-llvm-cov` is installed, run `cargo xtask test
coverage`; otherwise say it was not run. A number quoted in an issue may be
stale: `coverage.rs` wins. Add tests for new code instead of lowering a floor.

To save time while iterating, test only the crate you touched
(`cargo test -p hoshi-core`, `-p hoshi-controller`, `-p hoshi-desktop`),
then run the full set once at the end. If adding a dependency, drop `--locked`
for one `cargo build`, then confirm the `--locked` commands pass.

Do not `#[allow(...)]` a clippy lint, `#[ignore]` a test, or delete a test to
get green. If something won't pass, stop and report the exact error.

## 3a. Review rounds

Before merge, the reviewer may list follow-up nits in files your PR already
changes. They reach you automatically from the review workflow
(`.github/workflows/agent-codex.yml`), from an owner PR comment starting
`/codex-fix`, or as a task on the PR branch. To ask for a review yourself,
comment `@claude review` on the PR. Fix them
on that same branch (same scope rules: no new files, no behavior change unless
the list says so), rerun the §3 commands, and report what you changed. Don't
open a new issue or PR for them. If a nit would need a file outside the PR,
say so and skip it.

## 4. Finish report (keep it short)

1. Files changed (should match the task).
2. One-line summary per change.
3. Output tail of each verification command you ran (§3).
4. Anything you could not do and why.
