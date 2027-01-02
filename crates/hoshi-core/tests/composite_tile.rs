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
        assert_eq!(
            doc.composite_live_tile(tx, ty, &mut output),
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
    assert_eq!(
        doc.composite_live_tile(1, 1, &mut output),
        Err(Error::InvalidDimensions)
    );
    assert_eq!(output, [RED; 2]);
    doc.composite_tile(1, 1, &mut output[..1]).unwrap();
    assert_eq!(output, [CLEAR, RED]);
}

fn check_live(doc: &Document) -> u64 {
    let sampler = doc.sampler(true);
    for tx in 0..doc.width().div_ceil(TILE_SIZE) {
        let left = tx * TILE_SIZE;
        let width = TILE_SIZE.min(doc.width() - left);
        let mut pixels = vec![CLEAR; (width * doc.height()) as usize];
        doc.composite_live_tile(tx, 0, &mut pixels).unwrap();
        for (i, pixel) in (0..).zip(pixels) {
            assert_eq!(pixel, sampler.pixel(left + i % width, i / width));
        }
    }
    assert_eq!(doc.live_tile_revision(u32::MAX, 0), None);
    doc.live_tile_revision(0, 0).unwrap()
}

#[test]
fn stroke_revisions_follow_only_increased_coverage() {
    let mut doc = Document::new(300, 32).unwrap();
    assert_eq!(doc.live_tile_revision(0, 0), None);
    begin_stroke(&mut doc, 10., 12., RED);
    let initial = check_live(&doc);
    assert_eq!(doc.live_tile_revision(1, 0), None);
    doc.extend_stroke(Point::new(150., 12.)).unwrap();
    let first = check_live(&doc);
    assert_ne!(first, initial);
    let second = doc.live_tile_revision(1, 0).unwrap();
    doc.extend_stroke(Point::new(175., 12.)).unwrap();
    assert_eq!(check_live(&doc), first);
    assert_ne!(doc.live_tile_revision(1, 0), Some(second));
    let second = doc.live_tile_revision(1, 0).unwrap();
    doc.extend_stroke(Point::new(10., 12.)).unwrap();
    assert_eq!(check_live(&doc), first);
    assert_eq!(doc.live_tile_revision(1, 0), Some(second));
    assert_eq!(doc.live_tile_revision(2, 0), None);
    assert!(doc.extend_stroke(Point::new(f64::NAN, 0.)).is_err());
    assert_eq!(doc.live_tile_revision(1, 0), Some(second));
    doc.cancel_stroke();
    assert_eq!(doc.live_tile_revision(1, 0), None);
}

#[test]
fn shape_and_line_revisions_follow_geometry_and_paint() {
    use hoshi_core::{CurveKind, LineCap, LineCurve, Shape, ShapeKind, ShapeStyle};
    let mut doc = Document::new(150, 32).unwrap();
    let mut shape = Shape::new(ShapeKind::Rectangle, 4, 4, 130, 20, ShapeStyle::Fill(RED));
    doc.begin_shape(shape).unwrap();
    let start = check_live(&doc);
    assert_eq!(doc.live_tile_revision(1, 0), Some(start));
    doc.adjust_shape(shape).unwrap();
    assert_eq!(check_live(&doc), start);
    shape.width = 90;
    doc.adjust_shape(shape).unwrap();
    let resized = check_live(&doc);
    assert_ne!(resized, start);
    assert_eq!(doc.live_tile_revision(1, 0), None);
    shape.style = ShapeStyle::Fill(CLEAR);
    doc.adjust_shape(shape).unwrap();
    assert_ne!(check_live(&doc), resized);
    doc.cancel_shape();

    let mut line = LineCurve::straight(
        Point::new(3., 4.),
        Point::new(145., 12.),
        CurveKind::Straight,
        [LineCap::Flat; 2],
        3.,
        RED,
        Default::default(),
    );
    doc.begin_line(line).unwrap();
    let start = check_live(&doc);
    doc.adjust_line(line).unwrap();
    assert_eq!(check_live(&doc), start);
    line.points[1].y += 10.;
    doc.adjust_line(line).unwrap();
    let bent = check_live(&doc);
    assert_ne!(bent, start);
    assert_eq!(doc.live_tile_revision(1, 0), Some(bent));
}

#[test]
fn drag_and_effect_revisions_follow_transforms_and_parameters() {
    use hoshi_core::effects::{ParamValue, adjustments, defaults, validate};
    use hoshi_core::{HistoryLabel, geometry::Affine};
    let mut doc = Document::new(150, 32).unwrap();
    begin_stroke(&mut doc, 10., 12., RED);
    doc.commit_stroke().unwrap();
    doc.select_all().unwrap();
    doc.begin_pixel_drag(false).unwrap();
    let mut revision = check_live(&doc);
    for transform in [
        Affine::translate(4.5, 2.),
        Affine::scale(0.8, 1.),
        Affine::rotate_about(Point::new(10., 12.), 25.),
    ] {
        doc.update_pixel_drag_transform(transform).unwrap();
        let changed = check_live(&doc);
        assert_ne!(revision, changed);
        doc.update_pixel_drag_transform(transform).unwrap();
        assert_eq!(check_live(&doc), changed);
        revision = changed;
    }
    doc.set_pixel_resampling(Resampling::Nearest);
    let nearest = check_live(&doc);
    assert_ne!(nearest, revision);
    doc.set_pixel_resampling(Resampling::Nearest);
    assert_eq!(check_live(&doc), nearest);
    doc.cancel_pixel_drag();

    let effect = adjustments()
        .iter()
        .find(|e| e.history_label() == HistoryLabel::BrightnessContrast)
        .unwrap();
    doc.begin_effect(effect, defaults(effect.schema())).unwrap();
    let start = check_live(&doc);
    doc.set_effect_params(defaults(effect.schema())).unwrap();
    assert_eq!(check_live(&doc), start);
    let params = validate(effect.schema(), &[ParamValue::Int(40), ParamValue::Int(0)]).unwrap();
    doc.set_effect_params(params).unwrap();
    let brighter = check_live(&doc);
    assert_ne!(start, brighter);
    assert_eq!(doc.live_tile_revision(1, 0), Some(brighter));
    doc.cancel_effect();
    assert_eq!(doc.live_tile_revision(0, 0), None);
}

#[test]
fn dense_sparse_and_uniform_tiles_match_at_opacity_boundaries() {
    for (w, h) in [(1, 1), (129, 1), (300, 257)] {
        for background in [CLEAR, RED] {
            let pixels = PixelStore::new(w, h, background);
            let mut doc = Document::from_pixels(w, h, 96., pixels).unwrap();
            let mut seen = Observations::default();
            seen.check(&doc);
            let sparse = doc.add_layer("sparse").unwrap();
            begin_stroke(&mut doc, 0.5, 0.5, Color::rgba(1, 2, 3, 91));
            doc.commit_stroke().unwrap();
            let hidden = doc.duplicate_layer(sparse, "hidden").unwrap();
            doc.set_layer_properties(hidden, false, 255).unwrap();
            for opacity in [0, 1, 128, 254, 255] {
                doc.set_layer_properties(sparse, true, opacity).unwrap();
                seen.check(&doc);
            }
        }
        let pixels = (0..w * h)
            .map(|i| Color::rgba(71, i as u8, 94, (i % 255 + 1) as u8))
            .collect();
        let mut doc = Document::from_rgba(w, h, 96., pixels).unwrap();
        let mut seen = Observations::default();
        doc.set_layer_properties(0, true, 1).unwrap();
        seen.check(&doc);
        // A transparent background must leave the accumulated pixel unchanged.
        doc.add_layer("clear").unwrap();
        seen.check(&doc);
        for opacity in [0, 128, 254, 255] {
            doc.set_layer_properties(0, true, opacity).unwrap();
            seen.check(&doc);
        }
    }
}

#[test]
fn committed_selection_transforms_match_the_sampler_across_tiles() {
    use hoshi_core::geometry::Affine;
    let mut doc = Document::new(300, 257).unwrap();
    begin_stroke(&mut doc, 126., 126., RED);
    doc.commit_stroke().unwrap();
    doc.select(
        SelectionArea::Rectangle {
            x: 120.,
            y: 120.,
            width: 16.,
            height: 16.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    let mut seen = Observations::default();
    for transform in [
        Affine::translate(3.25, 4.),
        Affine::scale(1.2, 0.9),
        Affine::rotate_about(Point::new(128., 128.), 25.),
    ] {
        doc.begin_pixel_drag(false).unwrap();
        doc.update_pixel_drag_transform(transform).unwrap();
        doc.end_pixel_drag().unwrap();
        seen.check(&doc);
    }
}

#[test]
fn three_partial_layers_match_on_background_and_clipped_tiles() {
    let (width, height) = (TILE_SIZE + 3, TILE_SIZE + 5);
    let bottom = PixelStore::new(width, height, Color::rgba(185, 42, 91, 203));
    let mut doc = Document::from_pixels(width, height, 96., bottom).unwrap();
    doc.set_layer_properties(0, true, 219).unwrap();
    let mut middle = PixelStore::new(width, height, Color::rgba(21, 156, 67, 97));
    middle.set(0, 0, Color::rgba(42, 10, 97, 83)).unwrap();
    doc.import_layer(&middle, "middle").unwrap();
    doc.set_layer_properties(1, true, 128).unwrap();
    let mut top = PixelStore::new(width, height, Color::rgba(33, 71, 229, 109));
    top.set(width - 1, height - 1, Color::rgba(90, 56, 120, 170))
        .unwrap();
    doc.import_layer(&top, "top").unwrap();
    doc.set_layer_properties(2, true, 67).unwrap();

    Observations::default().check(&doc);
    let flattened = doc.flattened_pixels(None).unwrap();
    assert_eq!(
        flattened.background(),
        doc.sampler(false).pixel(TILE_SIZE, 0)
    );
    assert_eq!(flattened.to_vec(), doc.composite(false));
}
