use std::sync::Arc;

use crate::flood::{self, FloodMode, Tolerance, ToleranceAlpha};
use crate::geometry::{Frame, Point};
use crate::polygon::PolygonSet;
use crate::selection::{CombineMode, Selection, SelectionShape};
use crate::{ActiveEdit, Document, Error, HistoryLabel};

/// Source of the seed and candidate colors for a flood selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloodSampling {
    /// Raw pixels of the selected layer.
    Layer,
    /// Composite of visible layers without previews.
    Image,
}

/// How a new area combines with the current selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionMode {
    /// Discard the previous selection and use the new area.
    Replace,
    /// Include pixels in either the previous selection or the new area.
    Add,
    /// Remove the new area from the previous selection.
    Subtract,
    /// Keep only the intersection.
    Intersect,
    /// Keep only pixels belonging to exactly one of the two areas.
    Invert,
}

impl From<SelectionMode> for CombineMode {
    fn from(mode: SelectionMode) -> Self {
        match mode {
            SelectionMode::Replace => Self::Replace,
            SelectionMode::Add => Self::Union,
            SelectionMode::Subtract => Self::Exclude,
            SelectionMode::Intersect => Self::Intersect,
            SelectionMode::Invert => Self::Xor,
        }
    }
}

/// A selection area in document pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SelectionArea<'a> {
    /// Axis-aligned rectangle with its origin at the top-left corner.
    Rectangle {
        /// Left edge.
        x: f64,
        /// Top edge.
        y: f64,
        /// Horizontal extent.
        width: f64,
        /// Vertical extent.
        height: f64,
    },
    /// Ellipse inscribed in the specified frame.
    Ellipse(Frame),
    /// Freehand outline, closed implicitly.
    Lasso(&'a [Point]),
    /// One or more implicitly closed contours with non-zero fill and oppositely wound holes.
    Polygons(&'a [Vec<Point>]),
}

impl SelectionArea<'_> {
    /// Largest absolute polygon coordinate accepted by the geometry backend.
    pub const MAX_POLYGON_COORDINATE: f64 =
        <f64 as i_overlay::i_float::float::number::FloatNumber>::MAX_COORDINATE;

    fn combine(
        self,
        document: &Document,
        mode: SelectionMode,
    ) -> Result<(Option<Selection>, HistoryLabel), Error> {
        let coordinates;
        let traced;
        let (shape, label) = match self {
            SelectionArea::Rectangle {
                x,
                y,
                width,
                height,
            } => (
                SelectionShape::Rect {
                    x,
                    y,
                    width,
                    height,
                },
                HistoryLabel::RectangleSelect,
            ),
            SelectionArea::Ellipse(frame) => {
                (SelectionShape::Ellipse(frame), HistoryLabel::EllipseSelect)
            }
            SelectionArea::Lasso(points) => {
                coordinates = copy_points(points)?;
                (
                    SelectionShape::Lasso(&coordinates),
                    HistoryLabel::LassoSelect,
                )
            }
            SelectionArea::Polygons(polygons) => {
                if polygons.is_empty() || polygons.iter().any(|points| points.len() < 3) {
                    return Err(Error::InvalidShape);
                }
                let mut contours = Vec::new();
                contours
                    .try_reserve_exact(polygons.len())
                    .map_err(|_| Error::MemoryLimit)?;
                for points in polygons {
                    contours.push(copy_points(points)?);
                }
                // The traced path resolves non-zero winding during canvas clipping.
                traced = PolygonSet::from_canonical_contours(contours)
                    .map_err(|_| Error::InvalidShape)?;
                (
                    SelectionShape::Traced(&traced),
                    HistoryLabel::PasteSelection,
                )
            }
        };
        let canvas = (document.width(), document.height());
        let next = Selection::combine(document.selection(), shape, mode.into(), canvas)?;
        Ok((next, label))
    }
}

fn copy_points(points: &[Point]) -> Result<Vec<(f64, f64)>, Error> {
    let mut coordinates = Vec::new();
    coordinates
        .try_reserve_exact(points.len())
        .map_err(|_| Error::MemoryLimit)?;
    coordinates.extend(points.iter().map(|point| (point.x, point.y)));
    Ok(coordinates)
}

impl Document {
    /// Returns the committed selection, if any.
    pub(crate) fn selection(&self) -> Option<&Selection> {
        self.state.selection.as_deref()
    }

    /// Replaces the committed selection in one history step when it changes.
    pub(crate) fn set_selection(
        &mut self,
        next: Option<Selection>,
        label: HistoryLabel,
    ) -> Result<(), Error> {
        self.editable(self.state.selected)?;
        if next
            .as_ref()
            .is_some_and(|selection| selection.canvas() != (self.width(), self.height()))
        {
            return Err(Error::InvalidShape);
        }
        if next.as_ref() == self.selection() {
            return Ok(());
        }
        let mut after = self.state.clone();
        let finished = if let Some(floating) = after.floating.take() {
            let layer = after
                .layers
                .get_mut(floating.layer)
                .ok_or(Error::InvalidLayer)?;
            layer.pixels = Arc::new(floating.finished_layer(&layer.pixels, self.pixel_resampling)?);
            Some(after.clone())
        } else {
            None
        };
        after.selection = next.map(Arc::new);
        self.history.checkpoint_with_finished_pixels(
            &self.state,
            finished.as_ref(),
            &after,
            label,
        )?;
        self.state = after;
        Ok(())
    }

    /// Combines an area with the current selection in one history step if it changes.
    pub fn select(&mut self, area: SelectionArea<'_>, mode: SelectionMode) -> Result<(), Error> {
        self.editable(self.selected_layer())?;
        let (next, label) = area.combine(self, mode)?;
        self.set_selection(next, label)
    }

    /// Combines pixels matching the seed with the selection in one history step
    /// if it changes. An out-of-canvas seed leaves the selection untouched.
    pub fn select_flood(
        &mut self,
        seed: (u32, u32),
        tolerance: Tolerance,
        mode: FloodMode,
        alpha: ToleranceAlpha,
        sampling: FloodSampling,
        combine: SelectionMode,
    ) -> Result<(), flood::Error> {
        let mask = self.flood_region(seed, tolerance, mode, alpha, sampling)?;
        if tolerance.is_full() {
            self.combine_selection(
                self.canvas_selection(),
                combine.into(),
                HistoryLabel::MagicWand,
            )?;
            return Ok(());
        }
        let next = {
            let (traced, _reservation) = flood::trace(&mask)?;
            drop(mask);
            Selection::combine(
                self.selection(),
                SelectionShape::Traced(&traced),
                combine.into(),
                (self.width(), self.height()),
            )?
        };
        self.set_selection(next, HistoryLabel::MagicWand)?;
        Ok(())
    }

    /// Reports completion of flood, trace and replace for the release timing test.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn profile_wand(
        &self,
        seed: (u32, u32),
        sampling: FloodSampling,
        mut checkpoint: impl FnMut(),
    ) -> Result<(), flood::Error> {
        let mask = self.flood_region(
            seed,
            Tolerance::DEFAULT,
            FloodMode::Contiguous,
            ToleranceAlpha::Premultiplied,
            sampling,
        )?;
        checkpoint();
        let (traced, _reservation) = flood::trace(&mask)?;
        drop(mask);
        checkpoint();
        let _next = Selection::combine(
            self.selection(),
            SelectionShape::Traced(&traced),
            CombineMode::Replace,
            (self.width(), self.height()),
        )?;
        checkpoint();
        Ok(())
    }

    /// Samples the committed image or active layer, including floating pixels.
    pub(crate) fn flood_region(
        &self,
        seed: (u32, u32),
        tolerance: Tolerance,
        mode: FloodMode,
        alpha: ToleranceAlpha,
        sampling: FloodSampling,
    ) -> Result<crate::mask::MaskStore, flood::Error> {
        self.editable(self.selected_layer())?;
        let layer = self
            .layers()
            .get(self.selected_layer())
            .ok_or(Error::InvalidLayer)?;
        let floating = self
            .state
            .floating
            .as_deref()
            .filter(|floating| floating.layer == self.selected_layer());
        let image = self.sampler(false);
        let sample = |y, columns: std::ops::Range<u32>, row: &mut [crate::Color]| match sampling {
            FloodSampling::Layer => {
                layer.pixels.read_row(y, columns.clone(), row);
                if let Some(floating) = floating.filter(|f| {
                    f.affected_bounds()
                        .any(|(_, top, _, bottom)| (top..bottom).contains(&y))
                }) {
                    for (x, pixel) in columns.zip(row) {
                        *pixel = floating.pixel(*pixel, x, y, self.pixel_resampling);
                    }
                }
            }
            FloodSampling::Image => {
                for (x, pixel) in columns.zip(row) {
                    *pixel = image.pixel(x, y);
                }
            }
        };
        flood::flood_mask(
            sample,
            self.width(),
            self.height(),
            seed,
            tolerance,
            mode,
            alpha,
        )
    }

    /// Selects the whole canvas in one history step if it changes.
    pub fn select_all(&mut self) -> Result<(), Error> {
        self.editable(self.selected_layer())?;
        self.combine_selection(
            self.canvas_selection(),
            CombineMode::Replace,
            HistoryLabel::SelectAll,
        )
    }

    /// Clears the selection in one history step if any area was selected.
    pub fn deselect_all(&mut self) -> Result<(), Error> {
        self.set_selection(None, HistoryLabel::DeselectAll)
    }

    /// Selects the complement within the canvas, or the whole canvas if empty.
    pub fn invert_selection(&mut self) -> Result<(), Error> {
        self.editable(self.selected_layer())?;
        self.combine_selection(
            self.canvas_selection(),
            CombineMode::Xor,
            HistoryLabel::InvertSelection,
        )
    }

    /// Returns whether the committed selection is nonempty.
    pub fn has_selection(&self) -> bool {
        self.selection().is_some()
    }

    fn displayed_selection(&self) -> Option<&Selection> {
        match &self.active {
            Some(ActiveEdit::MoveSelection { preview, .. }) => preview.as_deref(),
            _ => self.selection(),
        }
    }

    /// Returns (left, top, right, bottom) with exclusive right and bottom edges.
    /// During a drag this shows the preview, or no bounds if it is empty.
    pub fn selection_bounds(&self) -> Option<(u32, u32, u32, u32)> {
        self.displayed_selection().map(Selection::bounds)
    }

    /// Returns the outline, including oppositely wound holes. During a drag
    /// this shows the preview, or no contours if it is empty.
    pub fn selection_contours(&self) -> Vec<Vec<Point>> {
        self.displayed_selection()
            .into_iter()
            .flat_map(Selection::contours)
            .map(|contour| contour.iter().map(|&(x, y)| Point::new(x, y)).collect())
            .collect()
    }

    /// Returns the combined outline without changing the selection or history.
    pub fn preview_selection_contours(
        &self,
        area: SelectionArea<'_>,
        mode: SelectionMode,
    ) -> Result<Vec<Vec<Point>>, Error> {
        let (next, _) = area.combine(self, mode)?;
        Ok(next
            .iter()
            .flat_map(Selection::contours)
            .map(|contour| contour.iter().map(|&(x, y)| Point::new(x, y)).collect())
            .collect())
    }

    fn canvas_selection(&self) -> SelectionShape<'static> {
        SelectionShape::Rect {
            x: 0.0,
            y: 0.0,
            width: f64::from(self.width()),
            height: f64::from(self.height()),
        }
    }

    fn combine_selection(
        &mut self,
        shape: SelectionShape<'_>,
        mode: CombineMode,
        label: HistoryLabel,
    ) -> Result<(), Error> {
        let next =
            Selection::combine(self.selection(), shape, mode, (self.width(), self.height()))?;
        self.set_selection(next, label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Anchor, BrushTip, Color, ImageTransform, Resampling, Shape, ShapeKind, ShapeStyle,
        StrokeBlend, StrokeStyle, configure_memory_budget, memory_usage,
    };

    fn rectangle() -> SelectionShape<'static> {
        SelectionShape::Rect {
            x: 2.,
            y: 1.,
            width: 8.,
            height: 5.,
        }
    }

    fn selection(document: &Document, shape: SelectionShape<'_>) -> Selection {
        Selection::combine(
            None,
            shape,
            CombineMode::Replace,
            (document.width(), document.height()),
        )
        .unwrap()
        .unwrap()
    }

    #[test]
    fn undo_redo_and_history_jump_restore_exact_contours() {
        let mut document = Document::new(24, 20).unwrap();
        let ellipse = SelectionShape::Ellipse(Frame {
            center: Point::new(10., 8.),
            width: 13.,
            height: 4.,
            angle_degrees: 42.,
            flip_horizontal: false,
            flip_vertical: false,
        });
        for shape in [rectangle(), ellipse, ellipse] {
            document
                .set_selection(Some(selection(&document, shape)), HistoryLabel::Rectangle)
                .unwrap();
        }
        assert_eq!(document.undo_len(), 2);
        assert!(document.undo().unwrap());
        assert_eq!(
            document.selection(),
            Some(&selection(&document, rectangle()))
        );
        assert!(document.undo().unwrap());
        assert_eq!(document.selection(), None);
        assert!(document.redo().unwrap());
        assert!(document.redo().unwrap());
        assert_eq!(document.selection(), Some(&selection(&document, ellipse)));
        assert!(document.go_to_history_step(1).unwrap());
        assert_eq!(
            document.selection(),
            Some(&selection(&document, rectangle()))
        );
    }

    #[test]
    fn geometry_edits_clear_selection_and_undo_brings_it_back() {
        let mut document = Document::new(24, 20).unwrap();
        document
            .set_selection(
                Some(selection(&document, rectangle())),
                HistoryLabel::Rectangle,
            )
            .unwrap();
        let anchor = Anchor { column: 1, row: 1 };
        type GeometryEdit = fn(&mut Document) -> Result<(), Error>;
        let edits: [GeometryEdit; 7] = [
            |doc: &mut Document| doc.resize_image(28, 16, 96., Resampling::Nearest),
            |doc| doc.resize_canvas(28, 16, Anchor { column: 1, row: 1 }, Color::TRANSPARENT),
            |doc| doc.transform_image(ImageTransform::FlipHorizontal),
            |doc| doc.transform_image(ImageTransform::FlipVertical),
            |doc| doc.transform_image(ImageTransform::RotateClockwise),
            |doc| doc.transform_image(ImageTransform::RotateCounterClockwise),
            |doc| doc.transform_image(ImageTransform::Rotate180),
        ];
        for edit in edits {
            edit(&mut document).unwrap();
            assert_eq!(document.selection(), None);
            assert!(document.undo().unwrap());
            assert_eq!(
                document.selection(),
                Some(&selection(&document, rectangle()))
            );
            assert_eq!((document.width(), document.height()), (24, 20));
        }
        document
            .resize_canvas(24, 20, anchor, Color::TRANSPARENT)
            .unwrap();
        assert_eq!(document.selection(), None);
    }

    #[test]
    fn live_shape_and_stroke_reject_selection_changes() {
        let mut document = Document::new(24, 20).unwrap();
        document
            .set_selection(
                Some(selection(&document, rectangle())),
                HistoryLabel::Rectangle,
            )
            .unwrap();
        document
            .begin_shape(Shape::new(
                ShapeKind::Rectangle,
                0,
                0,
                2,
                2,
                ShapeStyle::Fill(Color::rgba(0, 0, 0, 255)),
            ))
            .unwrap();
        assert_eq!(
            document.set_selection(None, HistoryLabel::Rectangle),
            Err(Error::ActiveShape)
        );
        document.cancel_shape();
        document
            .begin_stroke(
                StrokeStyle {
                    tip: BrushTip::DEFAULT,
                    blend: StrokeBlend::Erase,
                },
                Point::new(2., 2.),
            )
            .unwrap();
        assert_eq!(
            document.set_selection(None, HistoryLabel::Rectangle),
            Err(Error::ActiveStroke)
        );
        assert_eq!(
            document.selection(),
            Some(&selection(&document, rectangle()))
        );
        assert_eq!(document.undo_len(), 1);
    }

    #[test]
    fn layer_wand_samples_the_floating_copy() {
        let red = Color::rgba(255, 0, 0, 255);
        let blue = Color::rgba(0, 0, 255, 255);
        let pixels = crate::PixelStore::from_vec(3, 1, vec![red, blue, blue]).unwrap();
        let mut doc = Document::from_pixels(3, 1, 96., pixels).unwrap();
        doc.select(
            SelectionArea::Rectangle {
                x: 0.,
                y: 0.,
                width: 1.,
                height: 1.,
            },
            SelectionMode::Replace,
        )
        .unwrap();
        doc.move_pixels(1., 0., true).unwrap();
        doc.select_flood(
            (1, 0),
            Tolerance::new(0).unwrap(),
            FloodMode::Contiguous,
            ToleranceAlpha::Premultiplied,
            FloodSampling::Layer,
            SelectionMode::Replace,
        )
        .unwrap();
        assert_eq!(doc.selection_bounds(), Some((0, 0, 2, 1)));
        assert_eq!(doc.layers()[0].pixels().get(1, 0), red);
        assert!(!doc.has_floating());
    }

    fn run_budget_test(name: &str, test: impl FnOnce()) {
        const CHILD: &str = "HOSHI_SELECTION_MANIFEST_BUDGET_TEST";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("--exact")
                .arg(format!("selection_api::tests::{name}"))
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stdout)
            );
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
            return;
        }
        test();
    }

    #[test]
    fn checkerboard_wand_overlay_failure_is_atomic() {
        run_budget_test("checkerboard_wand_overlay_failure_is_atomic", || {
            let pixels = (0..32 * 32)
                .map(|i| Color::rgba(0, 0, 0, if (i + i / 32) % 2 == 0 { 255 } else { 0 }))
                .collect();
            let layer = crate::PixelStore::from_vec(32, 32, pixels).unwrap();
            let mut doc = Document::from_pixels(32, 32, 96., layer).unwrap();
            doc.select_all().unwrap();
            doc.deselect_all().unwrap();
            assert!(doc.undo().unwrap());
            let before = doc.selection_contours();
            let history = doc.history_steps();
            let baseline = memory_usage();
            // One mask tile and 512 four-point contours fit, but the overlay does not.
            configure_memory_budget(baseline + 128 * 1024).unwrap();
            assert_eq!(
                doc.select_flood(
                    (0, 0),
                    Tolerance::new(0).unwrap(),
                    FloodMode::Global,
                    ToleranceAlpha::Straight,
                    FloodSampling::Layer,
                    SelectionMode::Intersect,
                ),
                Err(flood::Error::Core(Error::MemoryLimit))
            );
            assert_eq!(doc.selection_contours(), before);
            assert_eq!(doc.history_steps(), history);
            assert_eq!(doc.redo_len(), 1);
            assert_eq!(memory_usage(), baseline);
            drop(doc);
            assert_eq!(memory_usage(), 0);
        });
    }

    #[test]
    fn second_archive_failure_preserves_placement_and_redo() {
        run_budget_test(
            "second_archive_failure_preserves_placement_and_redo",
            || {
                let mut doc = Document::new(128, 20).unwrap();
                doc.move_pixels(1., 0., true).unwrap();
                let leave_one_kib = || {
                    crate::MemoryReservation::new(crate::memory_budget() - memory_usage() - 1024)
                        .unwrap()
                };
                // Prove that the finish alone fits, then keep it as the redo entry.
                let limit = leave_one_kib();
                assert!(doc.finish_pixels().unwrap());
                drop(limit);
                let redo = doc.snapshot();
                assert!(doc.undo().unwrap());
                let before = doc.snapshot();
                let frame = doc.floating_frame().unwrap();
                let history = doc.history_steps();

                // Only the second manifest, with 128 zigzag vertices, exceeds 1 KiB.
                let mut points: Vec<_> =
                    (0..128).map(|x| (f64::from(x), f64::from(x % 2))).collect();
                points.extend([(127., 20.), (0., 20.)]);
                let next = selection(&doc, SelectionShape::Lasso(&points));
                let limit = leave_one_kib();
                assert_eq!(
                    doc.set_selection(Some(next), HistoryLabel::LassoSelect),
                    Err(Error::MemoryLimit)
                );
                drop(limit);

                assert_eq!(doc.snapshot(), before);
                assert_eq!(doc.floating_frame(), Some(frame));
                assert_eq!(doc.history_steps(), history);
                assert_eq!(doc.redo_len(), 1);
                assert!(doc.redo().unwrap());
                assert_eq!(doc.snapshot(), redo);
            },
        );
    }

    #[test]
    fn selection_manifest_budget_failure_rolls_back_the_edit() {
        run_budget_test(
            "selection_manifest_budget_failure_rolls_back_the_edit",
            || {
                let mut document = Document::new(24, 20).unwrap();
                let next = selection(&document, rectangle());
                configure_memory_budget(memory_usage() + 16).unwrap();
                assert_eq!(
                    document.set_selection(Some(next), HistoryLabel::Rectangle),
                    Err(Error::MemoryLimit)
                );
                assert_eq!(document.selection(), None);
                assert_eq!(document.undo_len(), 0);
            },
        );
    }
}
