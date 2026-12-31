# Hoshi project format, version 3

A `.hoshi` file stores sparse, straight-alpha RGBA8 layers, including RGB under
zero alpha. All integers are unsigned and little-endian. Records have no padding.
The file contains no undo history, executable content or external paths.

## Document

| Field in file order | Encoding and limits |
| --- | --- |
| Magic | Eight bytes `HOSHIPNT` |
| Version | u32, currently 3 |
| Width, height | u32 each, 1–262,144 pixels per axis |
| Resolution | u32, pixels per inch multiplied by 1000, range 1000–100,000,000 |
| Selected layer | u32, zero-based index below the layer count |
| Layer count | u32, 1–65,535 (`MAX_LAYERS`), subject to available memory |
| `pixel_format`, `blend_space`, `flags` | Three u8 fields at offsets 32, 33 and 34 respectively, all zero |
| Document chunks | One chunk list with its u32 count at offsets 35–38 |
| Layers | One record per layer, bottom to top |
| Checksum | u32 IEEE CRC-32 over every preceding byte, followed immediately by EOF |

The zero values select RGBA8, existing blending and no flags. Nonzero values
require a newer reader. This leaves room for formats such as 16-bit samples and
linear-light blending. With an empty document chunk list, layer data starts at
byte 39. The checksum detects accidental corruption and provides no authentication.

## Layers

| Field in record order | Encoding and limits |
| --- | --- |
| Name | u32 byte length, then 1–1024 bytes of nonblank UTF-8 |
| Visible, opacity | u8 visibility (0 or 1), u8 opacity (0–255) |
| Layer chunks | One chunk list |
| Default color | Four bytes R, G, B, A for all absent tiles |
| Tile count | u32, at most ceil(width / 128) × ceil(height / 128) |
| Tiles | One record per stored tile, in any order |

## Chunk lists

A u32 count from 0 through 64 precedes that many records. Each record contains
a four-byte tag, a u32 payload length of at most 16 MiB and exactly that many
bytes. Tags must be unique within a list. The same tag may appear in different
lists. The first byte must be an ASCII letter.

- Uppercase marks a critical chunk. The document list accepts one `ICCP` chunk.
  Other critical tags, including `BLND` in either list and `ICCP` in a layer
  list, give `NewerFeature`.
- Lowercase marks disposable data. The reader streams the payload through the
  checksum and discards it. Saving again omits it.

The `ICCP` payload contains the original, uncompressed bytes of an RGB display
or input ICC profile, at most 1 MiB. The profile describes the stored channel
values. Loading assigns it without converting any pixels. An absent profile
means sRGB. The writer omits `ICCP` for sRGB and writes empty layer chunk lists.
Malformed lists, duplicate tags and invalid or unsupported profiles give
`InvalidData`.

## Tiles

| Field in record order | Encoding and limits |
| --- | --- |
| Column, row | u32 `tx`, u32 `ty`, zero-based tile coordinates |
| Codec | u8 |
| Length | u32 payload size in bytes |
| Payload | Exactly length bytes |

Each position must be unique in its layer and inside the tile grid. The origin
is (128 × tx, 128 × ty). Crop the 128 × 128 tile to the right and bottom canvas
edges. The decoded size is four times the cropped width times the cropped
height, at most 65,536 bytes. Pixels are row-major RGBA with no row padding.
The writer omits tiles that match the layer default in every channel.

V3 readers accept at most 1,024 default-only tile records in total across all
layers. A higher count gives `InvalidData`. Hoshi's writer never emits these
records. V1 and V2 have no such limit.

Readers may share identical tiles in memory without changing the file format.

- Codec 0 stores raw pixels. Length must equal the decoded size.
- Codec 1 stores one LZ4 block without a size prefix or frame. Length must be
  at most `decoded_size + decoded_size / 255 + 16` bytes. Decoding
  must fill exactly the expected buffer. The writer uses this codec only when
  `lz4_flex::block::compress` produces fewer bytes than raw storage.
- Codecs 2–255 are reserved and give `NewerFeature`.

Invalid positions, lengths or compressed data give `InvalidData`. A checksum
mismatch gives `Checksum`. Unknown versions give `UnsupportedVersion`.

## Streaming and memory

The reader and writer stream through `std::io` without a fixed total file size
limit. Tiles and working buffers share the image-memory budget. The in-memory
encoder allows 43 bytes for header and checksum, 18 bytes plus the UTF-8 name
per layer and up to 13 bytes plus 65,536 raw bytes per allocated tile.
The reader reserves decoded space based on the canvas geometry before decoding.
A failed read leaves the open document unchanged. Desktop saves replace the
destination only after encoding, flushing and syncing a sibling temporary file.

## Version 2 compatibility

V2 ends its header after the layer count. It has no chunk lists. Visibility and
opacity are followed directly by the default color and tile count. Each tile
has the same coordinates and cropping as V3, followed directly by raw RGBA
without codec or length fields.

## Version 1 compatibility

V1 uses the V2 header, names and properties. Each layer stores width × height × 4
raw RGBA bytes directly after opacity, without a default color or tiles. The
reader streams dense pixels into tiled storage. Both legacy versions use the
same CRC and EOF rules. Saving either writes V3, which older builds cannot open.
