use hoshi_core::{
    BrushTip, Color, Document, Hardness, PixelStore, ProjectError, StrokeBlend, StrokeStyle,
    TILE_SIZE, configure_memory_budget, geometry::Point, memory_usage,
};
use std::time::Instant;

fn exports() -> Document {
    let mut paths: Vec<_> = std::fs::read_dir(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/blend/paintnet"
    ))
    .unwrap()
    .map(|entry| entry.unwrap().path())
    .filter(|path| path.extension().is_some_and(|ext| ext == "png"))
    .collect();
    paths.sort();
    let mut doc: Option<Document> = None;
    for path in paths {
        let name = path.file_name().unwrap().to_str().unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(std::fs::read(&path).unwrap()))
            .read_info()
            .unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let frame = reader.next_frame(&mut buf).unwrap();
        let colors = buf[..frame.buffer_size()]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[r, g, b, a]| Color::rgba(r, g, b, a))
            .collect();
        let pixels = PixelStore::from_vec(frame.width, frame.height, colors).unwrap();
        if let Some(d) = &mut doc {
            d.import_layer(&pixels, name).unwrap();
        } else {
            let mut d = Document::from_pixels(frame.width, frame.height, 96., pixels).unwrap();
            d.rename_layer(0, name).unwrap();
            doc = Some(d);
        }
    }
    doc.unwrap()
}

fn painting() -> Document {
    let mut d =
        Document::new_with_background(4096, 4096, 96., Color::rgba(255, 255, 255, 255)).unwrap();
    let tip = BrushTip::new(180., true)
        .unwrap()
        .with_hardness(Hardness::new(30).unwrap());
    for i in 0..16 {
        let style = StrokeStyle {
            tip,
            blend: StrokeBlend::Paint(Color::rgba(i * 16, 96, 184, 200)),
        };
        let y = 128. + 256. * f64::from(i);
        d.begin_stroke(style, Point::new(128., y)).unwrap();
        d.extend_stroke(Point::new(3968., 4096. - y)).unwrap();
        d.commit_stroke().unwrap();
    }
    d
}

// Run on both revisions with --release -- --ignored --nocapture.
#[test]
#[ignore = "manual release timing"]
fn measure_project_save() {
    for (label, doc) in [("paintnet", exports()), ("painting", painting())] {
        let mut times = Vec::new();
        let mut out = Vec::new();
        doc.write_project(&mut out).unwrap();
        for _ in 0..5 {
            out.clear();
            let start = Instant::now();
            doc.write_project(&mut out).unwrap();
            times.push(start.elapsed());
        }
        times.sort();
        println!(
            "{label} V{} {} bytes median {:?}",
            out[8],
            out.len(),
            times[2]
        );
    }
}

fn number(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn noise_tile(pixels: &mut PixelStore) {
    let mut noise = 17491u32;
    for y in 0..128 {
        for x in 0..128 {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let [r, g, b, a] = noise.to_le_bytes();
            pixels.set(x, y, Color::rgba(r, g, b, a)).unwrap();
        }
    }
}

// Budget counters are process-wide, including other tests' live documents.
fn isolated_budget() -> bool {
    const CHILD: &str = "HOSHI_TILE_BUDGET_TEST";
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", std::thread::current().name().unwrap()])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}"
    );
    false
}

#[test]
fn duplicated_layers_reopen_with_one_spare_tile() {
    if !isolated_budget() {
        return;
    }
    const TILE: u64 = 128 * 128 * 4;
    let mut pixels = PixelStore::new(256, 128, Color::TRANSPARENT);
    noise_tile(&mut pixels);
    let color = Color::rgba(20, 30, 40, 255);
    pixels.set(180, 64, color).unwrap();
    let mut doc = Document::from_pixels(256, 128, 96., pixels).unwrap();
    for _ in 0..4 {
        doc.duplicate_layer(0, "Copy").unwrap();
    }
    let original = memory_usage();
    let bytes = doc.encode_project().unwrap();
    assert_eq!(number(&bytes, 8), 3);
    drop(doc);
    assert_eq!(memory_usage(), 0);

    // Without sharing, ten resident tiles would exceed this three-tile budget.
    // Exercise both direct and buffered LZ4 decoding alongside the raw noise tile.
    for spare in [TILE, 2 * TILE] {
        configure_memory_budget(original + spare + 128).unwrap();
        let mut loaded = Document::decode_project(&bytes).unwrap();
        assert_eq!(memory_usage(), 2 * TILE);
        assert!(memory_usage().abs_diff(original) <= TILE);
        configure_memory_budget(1 << 30).unwrap();
        assert_eq!(loaded.layers().len(), 5);
        let mut expected = PixelStore::new(256, 128, Color::TRANSPARENT);
        noise_tile(&mut expected);
        expected.set(180, 64, color).unwrap();
        for layer in loaded.layers() {
            assert_eq!(layer.pixels(), &expected);
        }
        loaded.select_layer(1).unwrap();
        let erase = StrokeStyle {
            tip: BrushTip::DEFAULT,
            blend: StrokeBlend::Erase,
        };
        loaded.begin_stroke(erase, Point::new(180.5, 64.5)).unwrap();
        assert!(loaded.commit_stroke().unwrap());
        assert_ne!(loaded.layers()[1].pixels().get(180, 64), color);
        assert_eq!(loaded.layers()[0].pixels(), &expected);
    }
}

#[test]
fn layers_differing_by_one_pixel_remain_distinct() {
    let mut pixels = PixelStore::new(128, 128, Color::TRANSPARENT);
    pixels.set(0, 0, Color::rgba(1, 2, 3, 255)).unwrap();
    let mut doc = Document::from_pixels(128, 128, 96., pixels.clone()).unwrap();
    pixels.set(127, 127, Color::rgba(0, 0, 1, 0)).unwrap();
    doc.import_layer(&pixels, "Changed").unwrap();
    let loaded = Document::decode_project(&doc.encode_project().unwrap()).unwrap();
    assert_ne!(loaded.layers()[0].pixels(), loaded.layers()[1].pixels());
    assert_eq!(loaded.snapshot(), doc.snapshot());
}

#[test]
fn failed_index_reservation_disables_sharing_and_releases_previous_entries() {
    if !isolated_budget() {
        return;
    }
    let mut pixels = PixelStore::new(1, 1, Color::TRANSPARENT);
    pixels.set(0, 0, Color::rgba(1, 2, 3, 255)).unwrap();
    let mut doc = Document::from_pixels(1, 1, 96., pixels.clone()).unwrap();
    pixels.set(0, 0, Color::rgba(4, 5, 6, 255)).unwrap();
    doc.import_layer(&pixels, "Second").unwrap();
    doc.duplicate_layer(1, "Copy").unwrap();
    let bytes = doc.encode_project().unwrap();
    drop((doc, pixels));
    // Two pixels and one index entry fit. The second entry must fail.
    configure_memory_budget(8 + 64).unwrap();
    let loaded = Document::decode_project(&bytes).unwrap();
    assert_eq!(memory_usage(), 12);
    assert_eq!(loaded.layers()[1].pixels(), loaded.layers()[2].pixels());
}

#[test]
fn sparse_layers_round_trip_with_both_codecs() {
    let white = Color::rgba(255, 255, 255, 255);
    let mut pixels = PixelStore::new(389, 131, white);
    noise_tile(&mut pixels);
    pixels.set(130, 10, Color::rgba(0, 10, 90, 255)).unwrap();
    pixels.set(388, 130, Color::rgba(13, 14, 15, 0)).unwrap();
    let mut doc = Document::from_pixels(389, 131, 123.456, pixels).unwrap();
    doc.rename_layer(0, "A").unwrap();
    doc.add_layer("星").unwrap();
    doc.add_layer("overlay").unwrap();
    doc.set_layer_properties(1, false, 73).unwrap();
    doc.select_layer(0).unwrap();
    let bytes = doc.encode_project().unwrap();
    assert_eq!(number(&bytes, 8), 3);
    assert_eq!(&bytes[32..35], &[0; 3]);
    assert_eq!(number(&bytes, 35), 0);
    assert_eq!(number(&bytes, 39), 1);
    assert_eq!(&bytes[50..54], &[255; 4]);
    assert_eq!(number(&bytes, 54), 3);
    let mut pos = 58;
    let mut records = Vec::new();
    for _ in 0..3 {
        records.push((number(&bytes, pos), number(&bytes, pos + 4), bytes[pos + 8]));
        let length = number(&bytes, pos + 9);
        if bytes[pos + 8] == 0 {
            assert_eq!(length, 128 * 128 * 4);
        } else {
            assert!(
                length
                    < if number(&bytes, pos) == 3 {
                        5 * 3 * 4
                    } else {
                        128 * 128 * 4
                    }
            );
        }
        pos += 13 + length as usize;
    }
    records.sort();
    assert_eq!(records, [(0, 0, 0), (1, 0, 1), (3, 1, 1)]);
    let loaded = Document::decode_project(&bytes).unwrap();
    assert_eq!(loaded.snapshot(), doc.snapshot());
    assert_eq!(loaded.selected_layer(), 0);
    assert_eq!(loaded.layers()[0].pixels().background(), white);
}

#[test]
fn allocated_tile_restored_to_default_is_omitted() {
    let mut pixels = PixelStore::new(3, 3, Color::TRANSPARENT);
    pixels.set(1, 1, Color::rgba(1, 2, 3, 0)).unwrap();
    pixels.set(1, 1, Color::TRANSPARENT).unwrap();
    assert_eq!(pixels.tile_positions().count(), 1);
    let doc = Document::from_pixels(3, 3, 96., pixels).unwrap();
    assert_eq!(
        doc.encode_project().unwrap(),
        Document::new(3, 3).unwrap().encode_project().unwrap()
    );
}

fn checksum(mut data: Vec<u8>) -> Vec<u8> {
    data.extend_from_slice(&crc32fast::hash(&data).to_le_bytes());
    data
}

fn header(version: u32) -> Vec<u8> {
    let mut data = b"HOSHIPNT".to_vec();
    for value in [version, 1, 1, 96_000, 0, 1] {
        data.extend_from_slice(&value.to_le_bytes());
    }
    data
}

const LAYER: &[u8] = &[1, 0, 0, 0, b'A', 1, 93];
const SPARSE: &[u8] = &[0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const RGBA: &[u8] = &[5, 6, 7, 0];
const EMPTY: &[u8] = &[0; 4];

#[test]
fn legacy_pixels_and_properties_survive_upgrade() {
    for version in [1, 2] {
        let mut data = header(version);
        data.extend_from_slice(LAYER);
        if version == 2 {
            data.extend_from_slice(SPARSE);
        }
        data.extend_from_slice(RGBA);
        let doc = Document::decode_project(&checksum(data)).unwrap();
        assert_eq!(doc.layers()[0].pixels().get(0, 0), Color::rgba(5, 6, 7, 0));
        assert_eq!(doc.layers()[0].opacity(), 93);
        let saved = doc.encode_project().unwrap();
        assert_eq!(number(&saved, 8), 3);
        assert_eq!(
            Document::decode_project(&saved).unwrap().snapshot(),
            doc.snapshot()
        );
    }
}

fn v3(document: &[u8], layer: &[u8], codec: u8, payload: &[u8]) -> Vec<u8> {
    let mut data = header(3);
    data.extend_from_slice(&[0; 3]);
    for field in [document, LAYER, layer, SPARSE] {
        data.extend_from_slice(field);
    }
    data.push(codec);
    data.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    data.extend_from_slice(payload);
    checksum(data)
}

fn default_tile_project(counts: &[u32]) -> Vec<u8> {
    // A single row keeps each raw tile just one pixel high.
    let mut data = b"HOSHIPNT".to_vec();
    for value in [3, 1_025 * TILE_SIZE, 1, 96_000, 0, counts.len() as u32] {
        data.extend(value.to_le_bytes());
    }
    data.extend([0; 7]); // feature flags and empty document chunk list
    let tile = RGBA.repeat(TILE_SIZE as usize);
    for &count in counts {
        data.extend_from_slice(LAYER);
        data.extend_from_slice(EMPTY);
        data.extend_from_slice(RGBA);
        data.extend(count.to_le_bytes());
        for tx in 0..count {
            data.extend(tx.to_le_bytes());
            data.extend(0u32.to_le_bytes());
            data.push(0);
            data.extend((4 * TILE_SIZE).to_le_bytes());
            data.extend_from_slice(&tile);
        }
    }
    checksum(data)
}

#[test]
fn default_tile_limit_is_inclusive() {
    let doc = Document::decode_project(&default_tile_project(&[1_024])).unwrap();
    assert_eq!(doc.layers()[0].pixels().tile_positions().count(), 0);
}

#[test]
fn excess_default_tiles_across_the_file_release_memory() {
    if !isolated_budget() {
        return;
    }
    for counts in [&[1_025][..], &[1_024, 1]] {
        let data = default_tile_project(counts);
        let before = memory_usage();
        assert!(matches!(
            Document::decode_project(&data),
            Err(ProjectError::InvalidData)
        ));
        assert_eq!(memory_usage(), before);
    }
}

fn rejected(data: &[u8]) -> ProjectError {
    let mut open = Document::new(2, 2).unwrap();
    open.add_layer("keep").unwrap();
    let before = open.snapshot();
    let history = open.history_steps();
    let error = Document::decode_project(data)
        .map(|loaded| open = loaded)
        .unwrap_err();
    assert!(before.same_storage_as(&open));
    assert_eq!(history, open.history_steps());
    error
}

fn chunk(tag: &[u8; 4], len: u32) -> Vec<u8> {
    let mut list = 1u32.to_le_bytes().to_vec();
    list.extend_from_slice(tag);
    list.extend_from_slice(&len.to_le_bytes());
    list
}

#[test]
fn unsupported_features_are_distinct_from_corruption() {
    for (field, offset) in [("pixel_format", 32), ("blend_space", 33), ("flags", 34)] {
        let mut data = v3(EMPTY, EMPTY, 0, RGBA);
        data[offset] = 1;
        data.truncate(data.len() - 4);
        assert!(
            matches!(rejected(&checksum(data)), ProjectError::NewerFeature),
            "{field}"
        );
    }
    let icc = chunk(b"ICCP", 0);
    assert!(matches!(
        rejected(&v3(&icc, EMPTY, 0, RGBA)),
        ProjectError::InvalidData
    ));
    assert!(matches!(
        rejected(&v3(EMPTY, &icc, 0, RGBA)),
        ProjectError::NewerFeature
    ));
    for tag in [b"BLND", b"NEXT"] {
        let list = chunk(tag, 0);
        for data in [v3(&list, EMPTY, 0, RGBA), v3(EMPTY, &list, 0, RGBA)] {
            assert!(matches!(rejected(&data), ProjectError::NewerFeature));
        }
    }
    for codec in [2, 255] {
        assert!(matches!(
            rejected(&v3(EMPTY, EMPTY, codec, RGBA)),
            ProjectError::NewerFeature
        ));
    }
    assert!(matches!(
        rejected(&header(4)),
        ProjectError::UnsupportedVersion(4)
    ));
}

#[test]
fn ancillary_data_is_checksummed_then_discarded_per_list() {
    let mut list = chunk(b"note", 8193);
    list.extend_from_slice(&[42; 8193]);
    let mut data = v3(&list, &list, 0, RGBA);
    let loaded = Document::decode_project(&data).unwrap();
    assert_eq!(loaded.encode_project().unwrap(), v3(EMPTY, EMPTY, 0, RGBA));
    data[47] ^= 1;
    assert!(matches!(rejected(&data), ProjectError::Checksum));
}

#[test]
fn chunk_limit_is_inclusive_and_local_to_each_list() {
    let mut list = 64u32.to_le_bytes().to_vec();
    for index in 0..64 {
        list.extend_from_slice(format!("a{index:03}").as_bytes());
        list.extend_from_slice(EMPTY);
    }
    assert!(Document::decode_project(&v3(&list, &list, 0, RGBA)).is_ok());
    list[0] = 65;
    list.extend_from_slice(b"a064");
    list.extend_from_slice(EMPTY);
    assert!(matches!(
        rejected(&v3(&list, EMPTY, 0, RGBA)),
        ProjectError::InvalidData
    ));
}

#[test]
fn malformed_lists_and_payloads_are_rejected() {
    let mut duplicate = chunk(b"note", 0);
    duplicate[0] = 2;
    duplicate.extend_from_within(4..);
    for list in [
        duplicate,
        chunk(b"note", 16 * 1024 * 1024 + 1),
        chunk(b"1abc", 0),
    ] {
        assert!(matches!(
            rejected(&v3(EMPTY, &list, 0, RGBA)),
            ProjectError::InvalidData
        ));
    }
    let bound = lz4_flex::block::get_maximum_output_size(4);
    for payload in [
        lz4_flex::block::compress(&[1; 3]),
        lz4_flex::block::compress(&[1; 5]),
        vec![0; bound + 1],
        vec![0xff],
        vec![],
    ] {
        assert!(matches!(
            rejected(&v3(EMPTY, EMPTY, 1, &payload)),
            ProjectError::InvalidData
        ));
    }
    for len in [3, 5] {
        assert!(matches!(
            rejected(&v3(EMPTY, EMPTY, 0, &vec![0; len])),
            ProjectError::InvalidData
        ));
    }
    let valid = v3(EMPTY, EMPTY, 1, &lz4_flex::block::compress(RGBA));
    assert!(Document::decode_project(&valid).is_ok());
    for end in 0..valid.len() {
        assert!(matches!(rejected(&valid[..end]), ProjectError::InvalidData));
    }
}
