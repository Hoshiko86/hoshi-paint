# Contributing to Hoshi Paint

Thanks for your interest! Hoshi Paint aims for Paint.NET 5.2–level capability on
Windows, macOS and Linux. See [README.md](README.md) for building and
[docs/PARITY.md](docs/PARITY.md) for what's missing.

## How work is organised

- Planned work lives in GitHub issues. Each implementation issue lists the
  files it may change, the tests, and a stop condition.
- Architecture decisions are recorded in [docs/adr/](docs/adr/). The binding
  quality bar is [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md); contributor and
  agent rules are in [AGENTS.md](AGENTS.md).
- Before opening a pull request, run:
  ```sh
  cargo xtask test lint
  cargo xtask test unit
  ```
  CI also runs the native smoke tests and coverage floors on all three OSes
  ([docs/TESTING.md](docs/TESTING.md)).
- User-facing text goes in both translation catalogs (`apps/desktop/i18n/`),
  never in Rust code.

## License of contributions and sign-off (DCO)

Hoshi Paint is licensed under **GPL-3.0-only**. By contributing, you agree that
your contribution is licensed under the same terms.

We use the [Developer Certificate of Origin](https://developercertificate.org/)
(DCO) instead of a contributor license agreement. Add a sign-off line to every
commit, certifying that you wrote the change or otherwise have the right to
submit it under the project's license:

```
Signed-off-by: Your Name <you@example.com>
```

A consistent pseudonym and your GitHub noreply address
(`ID+username@users.noreply.github.com`, shown under GitHub Settings → Emails)
are fine; you don't need to publish your legal name or a personal email.
`git commit -s` adds it for you. Pull requests from outside contributors need
the sign-off on every commit.

## Name and logo

Forks and redistributed builds use their own name and icon; see
[TRADEMARKS.md](TRADEMARKS.md).
