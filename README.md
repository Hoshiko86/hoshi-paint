# Hoshi Paint

**Not just a clone. It's improved.**

A Rust raster editor inspired by the everyday drawing workflow of Paint.NET.
Targets: Windows, macOS, Ubuntu Linux, and eventually iOS/iPadOS.

**Status:** the Slint desktop app ([ADR 0006](docs/adr/0006-desktop-ui-toolkit.md)) sits above the UI-independent
document engine and input controller. It supports rectangle and ellipse
draw/adjust/commit, brush and eraser, a canvas Color Picker, undo/redo with
unlimited disk-backed history, Paint.NET-style canvas navigation, and a tool
options bar that follows the selected tool. Colors (hue/saturation wheel, RGB/HSV/hex/alpha,
named-color search and editable, saved palettes; see the [palette guide](docs/PALETTES.md)),
Layers and History are floating panels that snap to the window edges and each other, toggled from the panel rail
([window layout](docs/TOOL_PANELS.md)). This is not a completed v0.0.0 release.

Run `cargo run --package hoshi-desktop --locked`. See the
[desktop app guide](apps/desktop/README.md) for platform prerequisites,
controls and validation.

## Document management

The desktop app supports multiple document tabs, native Open/Save dialogs,
Save As/Save All, recent files, and unsaved-change prompts. Use `.hoshi` to retain
layers, or PNG/JPEG for flat images. See [document management](docs/DOCUMENT_MANAGEMENT.md)
for shortcuts, formats, and remaining Paint.NET parity work.

Canvases support up to **262,144 pixels per dimension** with sparse tiles, viewport
rendering, scanline resize and streaming native/PNG files. Actual dense content is
bounded by available memory; see [large-image support](docs/LARGE_IMAGES.md).
Undo history now uses [compressed disk storage](docs/DISK_HISTORY.md) with no fixed
16-entry cap; closing a document removes its temporary history.

## Development

Install Rust using rustup. The repository pins its toolchain in
`rust-toolchain.toml`; rustup installs the required components automatically.

```sh
cargo test --workspace --locked
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
```

No services or secrets are required for the application. The desktop app
uses Slint and platform runtime libraries; the core/controller stay UI-independent.
Use the existing checkout; cloud tasks are already isolated and do not need a
separate worktree.

## Plan

- [Release roadmap](docs/ROADMAP.md)
- [v0.0.0 specification](docs/V0_0_0.md)
- [Architecture decisions](docs/ARCHITECTURE.md)
- [UI framework evaluation](docs/UI_EVALUATION.md) (desktop decided in ADR 0006)
- [Issue-ready backlog](docs/BACKLOG.md)
- [Apple-host validation checklist](docs/IOS_SPIKE_CHECKLIST.md)

Native shapes follow **draw → adjust → commit to pixels**. They remain editable
only while active; committed shapes are raster pixels, with one undo entry.

## Support Hoshi Paint

Hoshi Paint is free and open source. If it's useful to you, you can support its
development through [GitHub Sponsors](https://github.com/sponsors/Hoshiko86).

## License

Copyright 2026 Hoshi Paint contributors. Licensed under GNU GPL version 3 only
(`GPL-3.0-only`); see [LICENSE](LICENSE). Third-party code and assets retain their
own terms; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). Earlier MIT
distributions retain their existing grants.

Development binary artifacts include the license and a corresponding source
archive with the locked Rust dependencies and build instructions.

Hoshi Paint is free and open source. Nightly builds are free; official signed
builds will support development ([release plan](docs/adr/0014-release-distribution.md)).
The name and logo identify official builds: see [TRADEMARKS.md](TRADEMARKS.md).
Contributions are welcome under the same license with a DCO sign-off: see
[CONTRIBUTING.md](CONTRIBUTING.md).
