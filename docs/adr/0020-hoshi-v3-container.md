# 0020. `.hoshi` version 3: compressed tiles and room to grow

- Status: Accepted (owner, 2026-12-27, PR 1118)
- Date: 2026-12-26
- Deciders: owner (approve), Claude (architect)
- Related: `docs/FILE_FORMAT.md`, ADR 0004 §5 and slice 7 (blend byte),
  ADR 0005 (profile chunk "in one version bump with ADR 0004"),
  `history_store.rs` (lz4 tile packs), `docs/V0_0_0.md` (versioned save/open)

## Context

- Version 2 stores every allocated 128×128 tile as raw RGBA8: 64 KiB per
  tile, with no compression (`FILE_FORMAT.md`). Painted art compresses
  well, and the history store already packs the same tiles with `lz4_flex`
  (pure Rust, builds for iOS).
- Three accepted plans each need a new field: ADR 0004 a per-layer blend
  mode, ADR 0005 an optional ICC profile, and ADR 0004 §2's allowed
  linear-light blend option. The owner also wants room for 16-bit layers.
  Paint.NET 5.2 already handles RGBA64 internally, and its 6.0 `.pdn` is
  planned to store 16 bits per channel ([roadmap][road], checked 2026-12-26).
- v0.0.0 ships versioned save/open. Once people's files exist, every layout
  change costs a reader path forever, so the container should be right first.

## Decision

**1. One bump to version 3, before v0.0.0.** The writer always writes V3.
The reader accepts V1, V2 and V3. Older builds reject V3 with the existing
"unsupported version" error, as V1 builds do with V2.

**2. Header.** It is V2's header plus three bytes after the layer count:

| Field | Values now | Reserved |
| --- | --- | --- |
| `pixel_format: u8` | 0 = RGBA8, straight alpha | 1 = RGBA16 straight, 2 = RGBA FP32 straight |
| `blend_space: u8` | 0 = encoded sRGB (Paint.NET) | 1 = linear light (ADR 0004 §2a) |
| `flags: u8` | 0 | bits reserved, must be 0 |

The pixel format sets the byte size of each layer default color and tile
pixel (4, 8 or 16 bytes). A reader that meets a reserved value fails with
`ProjectError::NewerFeature`, which never reads as corruption. The desktop
message says the file needs a newer Hoshi Paint.

**3. Extension chunks.** After the header, and after each layer's fixed
fields, comes a chunk list: `u32 count`, then per chunk `[u8; 4] tag`,
`u32 length` and `length` bytes. Like PNG, an uppercase first tag letter
means **critical**: a reader that doesn't know it fails with `NewerFeature`.
Lowercase means **ancillary**: unknown ones are skipped. Tags are unique
within their list, and each list holds at most 64 chunks of at most 16 MiB.
Ancillary chunks are **disposable by definition**: a reader that doesn't
know one drops it, and its next save omits it. Data whose loss would change
the image or the user's work must use a critical tag. Reserved tags: `ICCP` (document ICC profile, critical, ADR 0005) and `BLND`
(layer blend mode, critical, ADR 0004). Both are rejected until their
features land. V3 writers write empty lists today.

*Why chunks and not more fixed bytes:* each later field (profile, layer
lock, folder, metadata) then costs a tag, not a version bump and a new
reader path.

**4. Layer fields.** Name, visible and opacity are unchanged, followed by
the layer chunk list and the default color in the pixel format. Blend mode
travels as a `BLND` chunk (`u8` code as in `BlendMode`), and a writer omits
it for Normal. This replaces ADR 0004 §5's fixed byte.

**5. Tiles.** Per tile: `u32 tx`, `u32 ty`, `u8 codec`, `u32 length`,
payload. Codec 0 = raw row-major pixels. Codec 1 = one `lz4_flex` block of
the same bytes. The writer uses codec 1 only when it is smaller. The reader
knows the exact decoded size from the tile's cropped dimensions and the
pixel format. It reserves that size from the memory budget first, then
rejects a payload over the lz4 bound for that size or a decode that doesn't
fill the buffer exactly (`InvalidData`). Codes 2–255 are reserved for later
codecs (for example zstd or a channel-split filter) and need no version
bump. A reader that meets one fails with `NewerFeature`, not `InvalidData`,
because the file is valid.

**6. Unchanged:** a whole-file CRC-32 at the end, streaming read and write,
atomic save through a sibling temporary file, tile order unspecified, and
duplicates rejected. A tile equal to its layer default is not written.

## Alternatives considered

- **zstd.** Better ratio, but the maintained crate wraps C (an extra
  toolchain for iOS), and the pure-Rust crates were not evaluated. Codec 2
  can add it later without a bump.
- **Compress the whole file stream.** Simpler, but it loses random access
  to tiles and costs a full decode to read the header or a thumbnail.
- **Fixed bytes for blend mode and profile (ADR 0004 §5 as written).** Each
  future field would need another version and another reader path.
- **Wait for 16-bit layers to design the format.** v0.0.0 files would then
  need a migration. A reserved `pixel_format` value costs one byte now.

## Consequences

- Smaller files and less disk I/O on save. Typical gains for painted art
  are a guess until slice 1 measures them on the test fixtures. Small
  files grow by a few bytes.
- Save spends CPU on compression. lz4 is among the fastest codecs, and
  slice 1 records the save time on a large fixture.
- `docs/FILE_FORMAT.md` documents V3. ADR 0004 slice 7 shrinks to "write
  and read `BLND`", and ADR 0005's profile becomes an `ICCP` chunk.
- The reader is a saving path, so the independent auditor (ADR 0018)
  reviews the PR.

## Implementation slices

1. **FMT-1 V3 write and read** — `core/src/project.rs`,
   `core/src/project/read.rs`, `docs/FILE_FORMAT.md`, core tests, plus the
   desktop error text for `NewerFeature` (both locales) · — · round-trip
   V1/V2/V3; every reserved value and unknown critical chunk gives
   `NewerFeature`; ancillary chunks are skipped; malformed lz4 gives
   `InvalidData`; a fixture's measured size and save time go in the PR.
2. **BLND chunk** — part of ADR 0004 slice 7, after its slice 5.
3. **ICCP chunk** — part of ADR 0005's color-management slice.
4. **blend_space = 1** — with ADR 0004's linear-light option.
5. **pixel_format 1/2** — with 16-bit storage. Not planned yet.

## Parity notes

Hoshi's own format, not `.pdn`. Paint.NET's planned 6.0 format moves to 16
bits per channel. V3 keeps that road open without a second migration.

## Open questions

- Measured gain from lz4 on real paintings (slice 1 reports it).

[road]: https://paint.net/roadmap.html
