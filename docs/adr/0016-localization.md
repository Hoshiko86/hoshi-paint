# 0016. Localization: a language setting, more languages, live switching

- Status: Accepted (owner, 2026-12-21)
- Date: 2026-12-19
- Deciders: owner (approve), Claude (architect)
- Related: #32 (localization migration), #571 (SETTINGS epic), #567 (TEXT,
  IME), ADR 0005 (platform services), ADR 0006 (Slint), ADR 0011 slice 7
  (menu access keys), ADR 0012 (panel corners), ADR 0014 (release),
  `docs/ARCHITECTURE.md` (localization boundary), `docs/PARITY.md`
  (Languages row), `docs/IOS_SPIKE_CHECKLIST.md`

## Context

- **Today** (main, 2026-12-19): `apps/desktop/src/localization.rs` picks the
  first supported OS locale at launch (`sys-locale`, `lib.rs:320`), falls
  back to en-US, and honours a `HOSHI_LOCALE` override. Two flat JSON
  catalogs ship (`i18n/en-US.json`, `es-ES.json`, 437 keys) and are applied
  to each window's `Translations` global (not Slint's `@tr`). Placeholders are
  named (`{width}`). There is no language setting, no plural support, numbers
  are formatted in English (`262,144` is even baked into a catalog string),
  and `SupportedLocale` is a two-variant enum, so each language touches code.
- **Paint.NET 5.2** ([Translations][pdn], revision 24 Oct 2026, checked
  2026-12-19): 37 languages incl. Hebrew and Persian (RTL), Chinese
  (Simplified, Traditional), Japanese, Korean, Thai, Hindi. Settings →
  Language drop-down, then a **restart**. Translations are made on CrowdIn;
  new strings start as machine translation until translators improve them.
- **Slint 1.18.1** (our pin; checked in crate source 2026-12-19): the software
  renderer's `systemfonts` feature (on via `std`) lays text out with
  `parley` + `fontique`, so complex shaping, bidi reordering inside one
  `Text`, and system font fallback work. Slint has **no layout direction**:
  rows, menus and alignment never mirror on their own. `i-slint-common`
  already pulls in ICU4X 2.4 (`icu_plurals`, `icu_decimal`), so using them
  adds no new crate to the build.
- Hoshi has one owner and no translators yet.

## Decision

1. **Data stays as flat JSON, one file per locale.** Plurals use CLDR
   suffix keys (`layers_count_one`, `layers_count_other`, plus `_zero`,
   `_two`, `_few`, `_many` where the language needs them), the i18next v4
   layout that Weblate and CrowdIn read. en-US stays the source and the
   fallback. A sibling `i18n/context.json` gives translators a note per
   key (where it shows, noun or verb, rough width budget).
2. **One locale table.** `SupportedLocale` becomes data: tag, endonym
   ("Deutsch", "日本語"), catalog, direction, `Review` (`Unverified` or
   `Verified { date }`). Adding a language is a catalog plus one row.
   Matching follows BCP 47 with script defaults (`zh-TW`/`zh-HK` →
   Traditional, `zh`/`zh-SG` → Simplified, `pt` → `pt-BR`, `nb`/`no` →
   Norwegian).
3. **Formatting belongs to `Localizer`**, never core or controller:
   `plural(key, n, args)` via `icu_plurals`, `number`/`percent` via
   `icu_decimal` (so French shows `50 %` and `262 144`), units from catalog
   keys. Number fields accept the locale's decimal separator as well as `.`.
   Dates are not needed yet.
4. **Language setting:** Settings → User Interface → Language (#571), a
   drop-down of "System default (<endonym>)" and every shipped locale by
   its endonym, with "unverified" next to languages no native speaker has
   reviewed yet. Stored
   as `language` (BCP 47 tag or `system`) in the versioned settings file.
   Startup order: `HOSHI_LOCALE` → setting → OS locales → en-US.
5. **Live switching, a Hoshi extra over Paint.NET.** Picking a language
   swaps the `Localizer` and re-applies it to every root window, the menu
   bar and every Rust-made string (History rows, status bar, window title,
   tooltips with key hints). No restart. Until the live slice lands, the
   setting applies at next launch and says so.
6. **Translations are drafted by AI and checked by machines, then by
   people** (owner, 2026-12-20). Each new-language task drafts the whole
   catalog from en-US plus `context.json`, ships to users as
   `Review::Unverified`, and must pass the checks below. Anyone may correct
   an unverified catalog with a normal PR; a correction does not verify it.
   A native-speaker review of the whole catalog (directly or on Weblate,
   §11) flips it to `Verified`,
   recorded with the date in the locale table. `CONTRIBUTING.md` explains
   how to send a fix.
7. **Checks** (`cargo xtask test`, every catalog): same keys as en-US;
   same placeholders per key; every CLDR plural category the locale needs;
   menu keys have exactly one `&`, unique within their menu (CJK uses the
   Windows convention `ファイル(&F)`); no empty values. Two pseudo-locales
   for layout tests, made at runtime from en-US and reachable only through
   `HOSHI_LOCALE`: `en-XA` (accented, ~40 % longer) and `ar-XB` (mirrored
   RTL text). Smoke screenshots run in en-US, `en-XA`, `de-DE` and `ja-JP`
   to catch clipping.
8. **CJK, Thai, Hindi:** rely on system fonts; bundle none (a CJK family
   costs tens of MB). The locale sets `default-font-family` per script so
   Han text uses Japanese, Simplified or Traditional glyph forms as the
   language expects; a slice verifies on all three OSes and checks IME
   in the layer-name and color-name fields.
9. **RTL (Hebrew, Persian) ships last.** Text already shapes right, but
   without mirroring the shell reads backwards. A `Locale.rtl` flag mirrors
   the menu bar, options bar, dialogs' button order and panel corner
   defaults (ADR 0012); the canvas, rulers and image coordinates never
   mirror. If Slint adds a layout direction first, use it instead.
10. **Apple:** macOS and iPadOS bundles list shipped locales in
    `CFBundleLocalizations` so the system per-app language setting offers
    them. On iPadOS the Language row opens the system Settings page for
    Hoshi instead of an in-app list *(Apple guidance; unverified with our
    Slint iOS build)*.

11. **Human review runs on Weblate** (owner, 2026-12-20): Hosted Weblate's
    free Libre plan for public libre projects (160,000 hosted strings;
    Hoshi needs ~17,000 today, ~60,000 at parity, estimate). Before
    applying, the owner asks Weblate whether paid signed builds (ADR 0014)
    are allowed on Libre; if not, use a paid Hosted plan or self-host
    Weblate (free software). Weblate reads `i18n/*.json` as i18next v4
    JSON, shows `context.json` notes, and sends changes as PRs, so every
    translation still passes CI and review. CrowdIn lost: its free
    open-source licence requires no related commercial products.

## Alternatives considered

- **Slint `@tr` with gettext / bundled `.po`:** Slint selects bundled
  languages at runtime, but it means rewriting every `Translations.*`
  binding, our named-placeholder and test machinery, and gettext's plural
  forms are weaker than CLDR. Lost on migration cost.
- **Project Fluent (`.ftl`):** best plural and select support, but a new
  dependency family and a second file format beside JSON for 437 keys.
  Revisit if grammar-heavy strings (gender, cases) appear.
- **Restart like Paint.NET:** simplest, kept as the interim step only.
  Live switching is a few slices on top and lets translators and the owner
  compare languages instantly.
- **Bundle Noto CJK:** reliable glyphs everywhere, but installer size and
  font licences for one benefit Linux mostly gets from distro packages.

## Consequences

- Adding a language becomes a data task Codex can do in one PR.
- AI-drafted catalogs will have mistakes; the picker labels them
  "unverified", and checks catch structure but not meaning.
- Every Rust-made string needs a refresh path for live switching; new
  binders must register one (review checklist item).
- RTL users wait for the mirroring slice.

## Implementation slices

1. **L1 Locale table** — `localization.rs` (+ new `locales.rs`) · none ·
   two-variant enum replaced by data; BCP 47 matching tests; behaviour same.
2. **L2 Catalog checks** — `xtask/src/catalogs.rs`, `xtask/src/main.rs` ·
   L1 · §7 rules fail CI on a broken catalog.
3. **L3 Plurals** — `localization.rs`, `apps/desktop/Cargo.toml` · L1 ·
   `Localizer::plural` with `icu_plurals`; L2 checks categories.
4. **L4 Numbers** — `localization.rs`, `image_settings.rs` · L1 · locale
   numbers and percent; `262,144` leaves the catalog for a placeholder;
   inputs accept both separators.
5. **L5 Translator context** — `i18n/context.json` + test · none · a note
   for every key.
6. **L6 Pseudo-locales** — new `pseudo.rs`, `localization.rs` · L1 ·
   `en-XA`, `ar-XB`; smoke screenshots in `xtask/src/smoke.rs` (separate
   task if it needs a third file).
7. **L7 Language setting** — settings binder + settings `.slint` · L1 and
   #571's settings shell · picker + saved tag, applies at next launch.
8. **L8a Live switch: windows and menus** — `localization.rs`, `lib.rs` ·
   L7 · every root window and the menu bar re-apply; restart note gone.
9. **L8b Live switch: Rust-made text** — `history.rs`, `view_model.rs` ·
   L8a · History rows, status bar, title and key-hint tooltips refresh.
10. **L9 Fonts and IME** — `theme.rs`, `main-window.slint` · L1 ·
    per-script font family; owner checks screenshots on 3 OSes.
11. **L10 RTL mirroring** — split when filed · L6 · `Locale.rtl` shell.
12. **L11 Apple localizations** — release workflow (owner merge) · L1.
13. **L12 Weblate setup** — Weblate component settings + docs · L2, L5,
    owner's Weblate account · Weblate opens PRs that pass L2.
14. **L13 Translation fixes guide** — `CONTRIBUTING.md` · L1 · how to
    correct a string, run the checks, and what makes a catalog verified.
15. **Waves, one locale per task** (catalog + table row), after L2–L5:
    - Wave 1 (owner, 2026-12-20; en-US and es-ES already ship): de-DE,
      fr-FR, ru-RU after L2–L5; ja-JP and zh-CN (Simplified) after L9.
    - Wave 2: zh-TW, ko-KR, it-IT, pt-BR, pl-PL, nl-NL, uk-UA, tr-TR,
      th-TH, hi-IN.
    - Wave 3: be, bg, ca, co, cs, da, el, fi, hu, kk, lt, lv, nb, pt-PT,
      ro, sk, sl, sv, uz.
    - Wave 4 (after L10): he-IL, fa-IR.

## Parity notes

- All 37 Paint.NET languages after wave 4. Deliberate differences: live
  switching instead of a restart, and an honest "unverified" tag.
- Third-party language packs (Paint.NET forum) are out of scope.

## Open questions

1. Weblate: paid signed builds on the Libre plan? Placeholder check for
   `{name}` (not i18next's `{{name}}`) configured *(unverified)*.
2. Verify Slint passes the locale to `fontique` fallback for Han glyphs
   (L9), and that the macOS native menu bar updates live (L8a).

[pdn]: https://www.getpaint.net/doc/latest/Translations.html
