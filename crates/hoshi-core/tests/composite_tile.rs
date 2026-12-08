use hoshi_core::geometry::Point;
use hoshi_core::{
    Anchor, BrushTip, Color, Document, Error, PixelStore, Resampling, SelectionArea, SelectionMode,
    StrokeBlend, StrokeStyle, TILE_SIZE, TileSignature,
};

const CLEAR: Color = Color::TRANSPARENT;
const RED: Color = Color::rgba(255, 0, 0, 255);

#[derive(Default)]
struct Observations(Vec<(TileSignature, Vec<Color>)>);

impl Observations {
    fn check(&mut self, doc: &Document) -> Vec<TileSignature> {
        let sampler = doc.sampler(false);
        let mut signatures = Vec::new();
        for ty in 0..doc.height().div_ceil(TILE_SIZE) {
            for tx in 0..doc.width().div_ceil(TILE_SIZE) {
                let x = tx * TILE_SIZE;
                let y = ty * TILE_SIZE;
                let width = (doc.width() - x).min(TILE_SIZE);
                let height = (doc.height() - y).min(TILE_SIZE);
                let mut actual = vec![CLEAR; (width * height) as usize];
                doc.composite_tile(tx, ty, &mut actual).unwrap();
                let expected: Vec<_> = (y..y + height)
                    .flat_map(|row| (x..x + width).map(move |col| (col, row)))
                    .map(|(col, row)| sampler.pixel(col, row))
                    .collect();
                assert_eq!(actual, expected, "tile ({tx}, {ty})");

                let signature = doc.tile_signature(tx, ty).unwrap();
                if let Some((_, previous)) = self.0.iter().find(|(key, _)| *key == signature) {
                    assert_eq!(*previous, actual, "signature collision at ({tx}, {ty})");
                } else {
                    self.0.push((signature.clone(), actual));
                }
                signatures.push(signature);
            }
        }
        signatures
    }
}

fn begin_stroke(doc: &mut Document, x: f64, y: f64, color: Color) {
    doc.begin_stroke(
        StrokeStyle {
            tip: BrushTip::new(3., false).unwrap(),
            blend: StrokeBlend::Paint(color),
        },
        Point::new(x, y),
    )
    .unwrap();
}

fn next_random(seed: &mut u32) -> u32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    *seed
}

#[test]
fn seeded_layered_documents_match_the_sampler_including_fractional_floating_pixels() {
    let mut seed = 434;
    let mut observations = Observations::default();
    for copy in [false, true] {
        for resampling in [
            Resampling::Bicubic,
            Resampling::Nearest,
            Resampling::Bilinear,
        ] {
            let width = TILE_SIZE + 4 + next_random(&mut seed) % 7;
            let height = TILE_SIZE + 4 + next_random(&mut seed) % 9;
            let mut pixels = PixelStore::new(width, height, Color::rgba(91, 42, 8, 210));
            for _ in 0..64 {
                let x = next_random(&mut seed) % width;
                let y = next_random(&mut seed) % height;
                let [r, g, b, a] = next_random(&mut seed).to_le_bytes();
                pixels.set(x, y, Color::rgba(r, g, b, a)).unwrap();
            }

            let mut doc = Document::from_pixels(width, height, 96., pixels).unwrap();
            for visible in [false, true] {
                let index = doc.add_layer("paint").unwrap();
                for _ in 0..8 {
                    let x = next_random(&mut seed) % width;
                    let y = next_random(&mut seed) % height;
                    let [r, g, b, a] = next_random(&mut seed).to_le_bytes();
                    begin_stroke(
                        &mut doc,
                        f64::from(x),
                        f64::from(y),
                        Color::rgba(r, g, b, a),
                    );
                    doc.commit_stroke().unwrap();
                }
                doc.set_layer_properties(index, visible, 123).unwrap();
            }
            observations.check(&doc);
            doc.select_layer(0).unwrap();
            doc.set_pixel_resampling(resampling);
            doc.move_pixels(2.25, -1.5, copy).unwrap();
            observations.check(&doc);
            doc.finish_pixels().unwrap();
            observations.check(&doc);
        }
    }
}

fn changed(doc: &Document, observations: &mut Observations, previous: &mut Vec<TileSignature>) {
    let current = observations.check(doc);
    assert_ne!(previous[0], current[0]);
    *previous = current;
}

#[test]
fn signatures_follow_committed_layer_edits_and_history() {
    let mut doc = Document::new(TILE_SIZE + 1, TILE_SIZE + 1).unwrap();
    let mut observations = Observations::default();
    let blank = observations.check(&doc);
    begin_stroke(&mut doc, 4.5, 4.5, RED);
    assert_eq!(observations.check(&doc), blank);
    assert!(doc.commit_stroke().unwrap());
    let painted = observations.check(&doc);
    assert_ne!(painted[0], blank[0]);
    assert_eq!(painted[1..], blank[1..]);
    assert!(doc.undo().unwrap());
    assert_eq!(observations.check(&doc), blank);
    assert!(doc.redo().unwrap());
    assert_eq!(observations.check(&doc), painted);

    let mut signatures = painted;
    doc.add_layer("top").unwrap();
    changed(&doc, &mut observations, &mut signatures);
    doc.set_layer_properties(1, true, 128).unwrap();
    changed(&doc, &mut observations, &mut signatures);
    doc.set_layer_properties(1, false, 128).unwrap();
    changed(&doc, &mut observations, &mut signatures);
    begin_stroke(&mut doc, 4.5, 4.5, RED);
    assert!(doc.commit_stroke().unwrap());
    assert_eq!(observations.check(&doc), signatures);
    doc.set_layer_properties(1, true, 128).unwrap();
    changed(&doc, &mut observations, &mut signatures);
    doc.move_layer(1, 0).unwrap();
    changed(&doc, &mut observations, &mut signatures);
    doc.move_layer(0, 1).unwrap();
    changed(&doc, &mut observations, &mut signatures);
    let duplicate = doc.duplicate_layer(1, "copy").unwrap();
    changed(&doc, &mut observations, &mut signatures);
    doc.delete_layer(duplicate).unwrap();
    changed(&doc, &mut observations, &mut signatures);
    doc.resize_canvas(
        TILE_SIZE + 2,
        TILE_SIZE + 1,
        Anchor { column: 0, row: 0 },
        CLEAR,
    )
    .unwrap();
    changed(&doc, &mut observations, &mut signatures);
}

#[test]
fn floating_signatures_follow_committed_placement_and_ignore_live_drag() {
    for copy in [false, true] {
        let mut doc = Document::new(TILE_SIZE + 5, TILE_SIZE + 1).unwrap();
        begin_stroke(&mut doc, 4.5, 4.5, RED);
        assert!(doc.commit_stroke().unwrap());
        doc.select(
            SelectionArea::Rectangle {
                x: 2.,
                y: 2.,
                width: 5.,
                height: 5.,
            },
            SelectionMode::Replace,
        )
        .unwrap();

        let mut observations = Observations::default();
        let original = observations.check(&doc);
        doc.begin_pixel_drag(copy).unwrap();
        doc.update_pixel_drag(f64::from(TILE_SIZE) - 1.75, 0.)
            .unwrap();
        assert_eq!(observations.check(&doc), original);
        doc.end_pixel_drag().unwrap();
        let placed = observations.check(&doc);
        assert_eq!(placed[0] == original[0], copy);
        assert_ne!(placed[1], original[1]);
        assert_eq!(placed[2..], original[2..]);

        doc.move_pixels(0.5, 0., copy).unwrap();
        let mut signatures = observations.check(&doc);
        assert_ne!(signatures[1], placed[1]);
        doc.set_pixel_resampling(Resampling::Nearest);
        let nearest = observations.check(&doc);
        assert_ne!(nearest[1], signatures[1]);
        assert_eq!(nearest[2..], signatures[2..]);
        signatures = nearest;

        let before_finish = doc.try_composite(false).unwrap();
        assert!(doc.finish_pixels().unwrap());
        let finished = observations.check(&doc);
        assert_ne!(finished[1], signatures[1]);
        assert_eq!(finished[2..], original[2..]);
        assert!(doc.undo().unwrap());
        let restored = observations.check(&doc);
        assert_ne!(restored[1], signatures[1]); // Disk restore gets a fresh floating identity.
        assert_eq!(restored[2..], signatures[2..]);
        assert_eq!(doc.try_composite(false).unwrap(), before_finish);
        assert!(doc.redo().unwrap());
        assert_eq!(observations.check(&doc), finished);
    }
}

#[test]
fn invalid_tile_or_length_leaves_the_output_untouched() {
    let doc = Document::new(TILE_SIZE + 1, TILE_SIZE + 1).unwrap();
    let mut output = [RED; 2];
    for (tx, ty) in [(2, 0), (0, 2), (u32::MAX, u32::MAX)] {
        assert_eq!(doc.tile_signature(tx, ty), Err(Error::InvalidDimensions));
        assert_eq!(
            doc.composite_tile(tx, ty, &mut output),
            Err(Error::InvalidDimensions)
        );
    }
    assert_eq!(
        doc.composite_tile(1, 1, &mut output),
        Err(Error::InvalidDimensions)
    );
    assert_eq!(
        doc.composite_tile(1, 1, &mut []),
        Err(Error::InvalidDimensions)
    );
    assert_eq!(output, [RED; 2]);
    doc.composite_tile(1, 1, &mut output[..1]).unwrap();
    assert_eq!(output, [CLEAR, RED]);
}
